// Local trusted stdio adapter: the Rust editor owns the actual graph.
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { randomUUID } from 'node:crypto';

export const createEditorSessions = binary => {
  const sessions = new Map();
  const stop = session => {
    sessions.delete(session.id);
    session.child.kill();
  };
  const receive = async session => {
    let timer;
    try {
      const next = await Promise.race([
        session.lines.next(),
        new Promise((_, reject) => {
          timer = setTimeout(() => reject(new Error('editor response timeout; session closed')), 10000);
        })
      ]);
      if (next.done) throw new Error('editor process exited');
      if (next.value.startsWith('ERR ')) return { error: next.value.slice(4) };
      if (!next.value.startsWith('OK ')) throw new Error('invalid editor response');
      return { result: next.value.slice(3) };
    } catch (error) {
      stop(session);
      throw error;
    } finally { clearTimeout(timer); }
  };
  const open = async path => {
    if (!path.endsWith('.bnet')) throw new Error('editor requires .bnet');
    if (sessions.size >= 4) throw new Error('too many open editor sessions');
    const child = spawn(binary, ['edit-session', path], { stdio:['pipe','pipe','ignore'], windowsHide:true });
    const session = { id:randomUUID(), child, lines:createInterface({input:child.stdout})[Symbol.asyncIterator]() };
    child.on('error', () => stop(session));
    child.stdin.on('error', () => stop(session));
    child.on('close', () => sessions.delete(session.id));
    sessions.set(session.id,session);
    const reply=await receive(session);
    if (reply.result !== 'opened') { stop(session); throw new Error(reply.error || 'editor did not open'); }
    return {session:session.id};
  };
  const send = async (id, command) => {
    const session=sessions.get(id);
    if (!session) throw new Error('unknown or closed editor session');
    session.child.stdin.write(command+'\n');
    const reply=await receive(session);
    if (reply.error) throw new Error(reply.error);
    if (reply.result==='closed') {
      sessions.delete(id);
      session.child.stdin.end();
    }
    return reply;
  };
  const closeAll = () => { for (const session of sessions.values()) stop(session); };
  return {open,send,closeAll};
};
