//! Disposable local native-child artifact cache. A private .bopt file alone
//! is never provenance: the trusted application's Store independently records
//! the digest minted by its own checked compiler path. No external receipt API.
use super::{ir::Executable,Program,compile_package,native_shadow::bounded};
use binary_core::NodeId;
use binary_storage::Store;
use sha2::{Sha256,Digest};
use std::{fs,io::{Read,Write},path::{Path,PathBuf},process::{Command,Stdio},time::{Instant,SystemTime,UNIX_EPOCH}};
type R<T>=Result<T,String>;
const MAGIC:&[u8;8]=b"BOPT0001";
const MAX_PAYLOAD:usize=8*1024*1024;
const MAX_MANIFEST:usize=4096;
pub(super) const RECEIPT_PREFIX:&str="bopt-receipt-v1-";
const PAYLOAD_PREFIX:&str="bopt-payload-v1-";
const COMPILER_PREFIX:&str="bopt-compiler-v1-";
pub(super) struct Context<'a>{
    pub dir:&'a Path,pub anchor:NodeId,pub receipt_anchor:NodeId,pub unit_identity:&'a str,pub declaration:&'a str,pub operation:&'a str,
    pub source:&'a str,pub bundle:&'a[u8],pub allow_compile:bool,
}
fn hex(bytes:&[u8])->String{bytes.iter().map(|x|format!("{x:02x}")).collect()}
fn digest(bytes:&[u8])->String{hex(&Sha256::digest(bytes))}
fn file_digest(path:&Path)->R<String>{
    let mut input=fs::File::open(path).map_err(|_|"identity-open")?;
    let mut h=Sha256::new();let mut buf=[0;64*1024];let mut total=0usize;
    loop{let n=input.read(&mut buf).map_err(|_|"identity-read")?;if n==0{break;}total+=n;if total>512*1024*1024{return Err("identity-budget".into());}h.update(&buf[..n]);}
    Ok(hex(&h.finalize()))
}
fn compiler(dir:&Path)->R<(PathBuf,String)>{
    let paths=std::env::var_os("PATH").ok_or("rustc-unavailable")?;
    let name=if cfg!(windows){"rustc.exe"}else{"rustc"};
    let path=std::env::split_paths(&paths).map(|p|p.join(name)).find(|p|p.is_file()).ok_or("rustc-unavailable")?;
    let stage=temp(dir)?;let output=stage.0.join("compiler-id");
    let mut command=Command::new(&path);command.arg("-vV").stdin(Stdio::null()).stdout(fs::File::create(&output).map_err(|_|"rustc-identity")?).stderr(Stdio::null());
    bounded(command,5000).map_err(|_|"rustc-identity")?;
    let mut identity=Vec::new();fs::File::open(output).map_err(|_|"rustc-identity")?.take(16385).read_to_end(&mut identity).map_err(|_|"rustc-identity")?;
    if identity.is_empty()||identity.len()>16384{return Err("rustc-identity".into());}
    identity.extend(file_digest(&path)?.as_bytes());
    Ok((path,digest(&identity)))
}
fn hex_digest(s:&str)->bool{s.len()==64&&s.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))}
fn receipt_label(key:&str)->String{format!("{RECEIPT_PREFIX}{key}")}
fn payload_prefix(key:&str)->String{format!("{PAYLOAD_PREFIX}{key}-")}
fn compiler_prefix(key:&str)->String{format!("{COMPILER_PREFIX}{key}-")}
fn receipt(store:&Store,key:&str,anchor:NodeId)->R<Option<(NodeId,String,String)>>{
    let label=receipt_label(key);
    let Some(node)=store.symbols().resolve(&label)else{return Ok(None);};
    let labels=store.symbols().labels_of(node);let prefix=payload_prefix(key);let tool_prefix=compiler_prefix(key);
    let payload=labels.iter().find_map(|l|l.strip_prefix(&prefix)).filter(|p|hex_digest(p)).ok_or("receipt-malformed")?;
    let compiler=labels.iter().find_map(|l|l.strip_prefix(&tool_prefix)).filter(|p|hex_digest(p)).ok_or("receipt-malformed")?;
    if labels.len()!=3||!labels.contains(&label)||store.graph().in_degree(node)!=0||store.graph().outgoing(node)!=[anchor]{
        return Err("receipt-malformed".into());
    }
    Ok(Some((node,payload.to_owned(),compiler.to_owned())))
}
fn record(store:&mut Store,key:&str,anchor:NodeId,payload:&str,compiler:&str)->R<()>{
    if !hex_digest(payload)||!hex_digest(compiler)||!store.graph().node_exists(anchor){return Err("receipt-input".into());}
    let old=receipt(store,key,anchor)?;
    if old.as_ref().is_some_and(|(_,p,c)|p==payload&&c==compiler){return Ok(());}
    let mut b=store.builder();
    let node=if let Some((node,old,tool))=old{
        b.unbind_symbol(&format!("{}{old}",payload_prefix(key)));b.unbind_symbol(&format!("{}{tool}",compiler_prefix(key)));node
    }else{
        let node=b.create_node();b.bind_symbol(&receipt_label(key),node);b.connect(node,anchor);node
    };
    b.bind_symbol(&format!("{}{payload}",payload_prefix(key)),node);
    b.bind_symbol(&format!("{}{compiler}",compiler_prefix(key)),node);
    store.commit(&b.build()).map_err(|_|"receipt-commit")?;Ok(())
}
fn private_dir(path:&Path)->R<()>{
    match fs::symlink_metadata(path){
        Ok(m) if m.is_dir()&&!m.file_type().is_symlink()=>{},
        Ok(_)=>return Err("cache-path".into()),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{
            fs::create_dir(path).map_err(|_|"cache-create")?;
            #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;fs::set_permissions(path,fs::Permissions::from_mode(0o700)).map_err(|_|"cache-permissions")?;}
        },
        Err(_)=>return Err("cache-path".into()),
    }
    #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;if fs::metadata(path).map_err(|_|"cache-path")?.permissions().mode()&0o077!=0{return Err("cache-permissions".into());}}
    Ok(())
}
fn read_package(path:&Path,manifest:&str,expected:&str)->R<Vec<u8>>{
    let m=fs::symlink_metadata(path).map_err(|_|"cache-missing")?;
    if !m.is_file()||m.file_type().is_symlink(){return Err("cache-path".into());}
    if m.len()>((MAX_MANIFEST+MAX_PAYLOAD+12)as u64){return Err("cache-size".into());}
    let mut f=fs::File::open(path).map_err(|_|"cache-read")?;
    let mut header=[0u8;12];f.read_exact(&mut header).map_err(|_|"cache-header")?;
    if &header[..8]!=MAGIC{return Err("cache-header".into());}
    let n=u32::from_le_bytes(header[8..].try_into().unwrap())as usize;
    if n>MAX_MANIFEST{return Err("cache-manifest-budget".into());}
    let mut data=vec![0;n];f.read_exact(&mut data).map_err(|_|"cache-manifest")?;
    if data!=format!("{manifest}payload-sha256={expected}\n").as_bytes(){return Err("cache-manifest-mismatch".into());}
    let mut bytes=Vec::new();f.take((MAX_PAYLOAD+1)as u64).read_to_end(&mut bytes).map_err(|_|"cache-payload")?;
    if bytes.is_empty()||bytes.len()>MAX_PAYLOAD||digest(&bytes)!=expected{return Err("cache-payload-mismatch".into());}
    Ok(bytes)
}
struct Temp(PathBuf);
impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
fn temp(parent:&Path)->R<Temp>{
    let path=parent.join(format!(".build-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"clock")?.as_nanos()));
    fs::create_dir(&path).map_err(|_|"cache-temp")?;
    #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;fs::set_permissions(&path,fs::Permissions::from_mode(0o700)).map_err(|_|"cache-permissions")?;}
    Ok(Temp(path))
}
// Bound only the disposable cache directory, never scan the authority
// graph or automatically delete a version's receipt.
fn cache_budget(dir:&Path,replacing:&Path,new_size:usize)->R<()>{
    let mut count=0usize;let mut bytes=new_size as u64;
    for (visited,entry) in fs::read_dir(dir).map_err(|_|"cache-directory")?.enumerate(){
        if visited>=256{return Err("cache-directory-budget".into());}
        let entry=entry.map_err(|_|"cache-directory")?;let path=entry.path();
        if path==replacing||!path.extension().is_some_and(|e|e=="bopt"){continue;}
        let meta=entry.metadata().map_err(|_|"cache-directory")?;
        if !entry.file_type().map_err(|_|"cache-directory")?.is_file(){return Err("cache-path".into());}
        count+=1;bytes=bytes.checked_add(meta.len()).ok_or("cache-directory-budget")?;
        if count>=128||bytes>64*1024*1024{return Err("cache-directory-budget".into());}
    }
    if bytes>64*1024*1024{return Err("cache-directory-budget".into());}
    Ok(())
}
fn install(path:&Path,manifest:&str,payload:&[u8],key:&str,anchor:NodeId,store:&mut Store,dir:&Path,compiler:&str)->R<()>{
    let payload_digest=digest(payload);
    let manifest=format!("{manifest}payload-sha256={payload_digest}\n");
    if manifest.len()>MAX_MANIFEST||payload.len()>MAX_PAYLOAD||payload.is_empty(){return Err("cache-size".into());}
    cache_budget(dir,path,12+manifest.len()+payload.len())?;
    let temp=temp(dir)?;let temporary=temp.0.join("unit.bopt");
    let mut file=fs::OpenOptions::new().create_new(true).write(true).open(&temporary).map_err(|_|"cache-create")?;
    #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;file.set_permissions(fs::Permissions::from_mode(0o600)).map_err(|_|"cache-permissions")?;}
    file.write_all(MAGIC).and_then(|_|file.write_all(&(manifest.len()as u32).to_le_bytes())).and_then(|_|file.write_all(manifest.as_bytes())).and_then(|_|file.write_all(payload)).and_then(|_|file.sync_all()).map_err(|_|"cache-write")?;
    drop(file);
    if let Ok(m)=fs::symlink_metadata(path){
        if !m.is_file()||m.file_type().is_symlink(){return Err("cache-path".into());}
        #[cfg(windows)]{fs::remove_file(path).map_err(|_|"cache-replace")?;}
    }
    fs::rename(temporary,path).map_err(|_|"cache-publish")?;
    // Publish the independent authoritative receipt after payload installation.
    // A crash in between leaves a disposable untrusted file, never an approved
    // executable. A lost payload with a receipt simply rebuilds.
    record(store,key,anchor,&payload_digest,compiler)
}
pub(super) fn prepare(unit:&Executable,generated:&str,context:Context<'_>,store:&mut Store)->R<Vec<u8>>{
    let dir=context.dir.join("bopt-cache");private_dir(&dir)?;
    let current_compiler=if context.allow_compile{Some(compiler(&dir)?)}else{None};
    let host=file_digest(&std::env::current_exe().map_err(|_|"host-identity")?)?;
    let ir=compile_package(&Program(unit.clone(),None,None)).map_err(|_|"ir-identity")?;
    let manifest=format!("format=bopt-native-child-v2\noperation={}\ndeclaration={}\nanchor={}\nreceipt-anchor={}\nunit-identity={}\nsource-sha256={}\ndependency-source-sha256={}\nir-sha256={}\ncode-sha256={}\nhost-sha256={}\ntarget={}-{}\nabi=bina2-int-bool-cache-read-v1\nsecurity=read-only-generation-verified-v1\ncompile=opt3-overflow-checked-panic-abort\n",
        context.operation,context.declaration,context.anchor.0,context.receipt_anchor.0,context.unit_identity,digest(context.source.as_bytes()),hex(context.bundle),digest(&ir),digest(generated.as_bytes()),host,std::env::consts::OS,std::env::consts::ARCH);
    let key=digest(manifest.as_bytes());
    let path=dir.join(format!("{key}.bopt"));
    if let Some((_,expected,receipt_compiler))=receipt(store,&key,context.receipt_anchor)?{
        if current_compiler.as_ref().is_none_or(|(_,identity)|identity==&receipt_compiler){
            let exact_manifest=format!("{manifest}compiler-sha256={receipt_compiler}\n");
            match read_package(&path,&exact_manifest,&expected){
                Ok(bytes)=>{eprintln!("BINA_BOPT hit bytes={} load_only={}",bytes.len(),!context.allow_compile);return Ok(bytes);},
                Err(reason)=>eprintln!("BINA_BOPT rebuild reason={reason}"),
            }
        }else{eprintln!("BINA_BOPT rebuild reason=compiler-changed");}
    }else{eprintln!("BINA_BOPT miss reason=no-receipt");}
    let Some((rustc,toolchain))=current_compiler else{return Err("load-only-cache-unavailable".into());};
    let manifest=format!("{manifest}compiler-sha256={toolchain}\n");
    let temp=temp(&dir)?;let src=temp.0.join("hot.rs");let exe=temp.0.join(if cfg!(windows){"hot.exe"}else{"hot"});
    fs::write(&src,generated).map_err(|_|"write-source")?;
    let start=Instant::now();let mut compile=Command::new(rustc);
    compile.args(["--edition=2021","-C","opt-level=3","-C","overflow-checks=yes","-C","panic=abort"]).arg(&src).arg("-o").arg(&exe).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    bounded(compile,5000)?;
    let ms=start.elapsed().as_secs_f64()*1000.;
    let mut bytes=Vec::new();fs::File::open(&exe).map_err(|_|"compiled-open")?.take((MAX_PAYLOAD+1)as u64).read_to_end(&mut bytes).map_err(|_|"compiled-read")?;
    install(&path,&manifest,&bytes,&key,context.receipt_anchor,store,&dir,&toolchain)?;
    eprintln!("BINA_BOPT compiled bytes={} compile_ms={ms:.3}",bytes.len());
    Ok(bytes)
}
