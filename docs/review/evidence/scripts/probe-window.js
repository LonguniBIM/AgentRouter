// Read-only: read rateLimits 3 times ~8s apart and compare resetsAt with now.
const { spawn } = require('child_process');
const p = spawn('codex', ['app-server'], { stdio: ['pipe', 'pipe', 'ignore'] });
let buf = '', id = 0; const pend = new Map();
p.stdout.on('data', d => { buf += d; let i; while ((i = buf.indexOf('\n')) >= 0) { const l = buf.slice(0, i); buf = buf.slice(i + 1); try { const m = JSON.parse(l); if (m.id && pend.has(m.id)) { pend.get(m.id)(m); pend.delete(m.id); } } catch {} } });
const call = (method, params) => new Promise(r => { const i = ++id; pend.set(i, r); p.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: i, method, params }) + '\n'); });
const sleep = ms => new Promise(r => setTimeout(r, ms));
(async () => {
  await call('initialize', { clientInfo: { name: 'aq-probe', version: '0' }, capabilities: { experimentalApi: true } });
  p.stdin.write('{"jsonrpc":"2.0","method":"initialized"}\n');
  for (let k = 0; k < 3; k++) {
    const r = (await call('account/rateLimits/read', {})).result.rateLimits; const now = Date.now() / 1000;
    for (const w of ['primary', 'secondary']) { const x = r[w]; console.log(`read${k} ${w.padEnd(9)} used=${String(x.usedPercent).padStart(3)}%  win=${x.windowDurationMins}m  resetsAt-now=${((x.resetsAt - now) / 60).toFixed(2)} min  resetsAt=${x.resetsAt}`); }
    await sleep(8000);
  }
  p.kill(); process.exit(0);
})();
setTimeout(() => { p.kill(); process.exit(1); }, 60000);
