//! Isolated benchmark-only generic integer storage, shared by interpreted and
//! compiled paths. No Bina hash algorithm here.
use std::collections::HashMap;
#[derive(Default)]
pub struct State {
    array:Option<Vec<i64>>,
    map:Option<HashMap<i64,i64>>,
}
pub const OPS:[(&str,&str,&[bool],bool);8]=[
    ("array","new",&[false,false],false),
    ("array","get",&[false,false],false),
    ("array","set",&[false,false,false],true),
    ("hashmap","new",&[],false),
    ("hashmap","get",&[false,false],false),
    ("hashmap","set",&[false,false,false],true),
    ("bench","check",&[true],true),
    ("hashmap","with_capacity",&[false],false),
];
impl State {
    pub fn layout_capacity(&self)->usize {if let Some(a)=&self.array{a.len()/2}else{self.map.as_ref().unwrap().capacity()}}
    pub fn invoke(&mut self,op:usize,a:&[i64])->i64 {
        assert_eq!(a.len(),OPS[op].2.len());
        match op {
            0=>{assert!(self.array.is_none()&&self.map.is_none());let n=usize::try_from(a[0]).unwrap();assert!(n<=65_536);self.array=Some(vec![a[1];n]);1},
            1=>{assert_eq!(a[0],1);self.array.as_ref().unwrap()[usize::try_from(a[1]).unwrap()]},
            2=>{assert_eq!(a[0],1);self.array.as_mut().unwrap()[usize::try_from(a[1]).unwrap()]=a[2];1},
            3=>{assert!(self.array.is_none()&&self.map.is_none());self.map=Some(HashMap::new());2},
            4=>{assert_eq!(a[0],2);*self.map.as_ref().unwrap().get(&a[1]).unwrap()},
            5=>{assert_eq!(a[0],2);let m=self.map.as_mut().unwrap();assert!(m.contains_key(&a[1])||m.len()<65_536);m.insert(a[1],a[2]);1},
            6=>{assert_eq!(a[0],1,"Bina benchmark check failed");1},
            7=>{assert!(self.array.is_none()&&self.map.is_none());let n=usize::try_from(a[0]).unwrap();assert!(n<=65_536);self.map=Some(HashMap::with_capacity(n));2},
            _=>unreachable!(),
        }
    }
}
