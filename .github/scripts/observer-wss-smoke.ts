import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const binary = process.argv[2];
if (!binary) throw new Error('Usage: bun .github/scripts/observer-wss-smoke.ts <observer-binary>');

const home = await mkdtemp(join(tmpdir(), 'observer-wss-'));
const key = join(home, 'key.pem');
const cert = join(home, 'cert.pem');
const config = join(home, 'openssl.cnf');
const token = 'observer-wss-fixture';

try {
  await Bun.write(config, `[req]
  distinguished_name = name
  x509_extensions = server
  prompt = no
  [name]
  commonName = observer-wss-fixture
  [server]
  basicConstraints = critical,CA:FALSE
  keyUsage = critical,digitalSignature,keyEncipherment
  extendedKeyUsage = serverAuth
  subjectAltName = IP:127.0.0.1
  `);
  const certificate = Bun.spawnSync([
    'openssl', 'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '1', '-config', config,
    '-keyout', key, '-out', cert,
  ], { stdout: 'ignore', stderr: 'pipe', timeout: 10_000 });
  if (!certificate.success) throw new Error(certificate.stderr.toString());

  const hello = Promise.withResolvers<'hello'>();
  const server = Bun.serve({
    hostname: '127.0.0.1',
    port: 0,
    tls: { key: Bun.file(key), cert: Bun.file(cert) },
    fetch(request, server) {
      if (new URL(request.url).pathname !== '/ws/ingest' || request.headers.get('authorization') !== `Bearer ${token}`) {
        return new Response(null, { status: 401 });
      }
      if (server.upgrade(request)) return;
      return new Response(null, { status: 400 });
    },
    websocket: {
      message(_socket, message) {
        const frame = JSON.parse(message.toString());
        if (frame.type === 'hello' && frame.environment?.label === 'wss-fixture') hello.resolve('hello');
      },
    },
  });

  try {
    const child = Bun.spawn([
      resolve(binary), '--ingester-url', `wss://127.0.0.1:${server.port}/ws/ingest`, '--env', 'wss-fixture',
    ], {
      cwd: home,
      env: {
        PATH: process.env.PATH,
        HOME: home,
        XDG_CONFIG_HOME: join(home, 'config'),
        XDG_DATA_HOME: join(home, 'data'),
        XDG_CACHE_HOME: join(home, 'cache'),
        XDG_STATE_HOME: join(home, 'state'),
        AGENT_STATUS_LOG_TO_DISK: 'false',
        AGENT_STATUS_TOKEN: token,
        SSL_CERT_FILE: cert,
      },
      stdout: 'ignore',
      stderr: 'pipe',
      timeout: 15_000,
      killSignal: 'SIGKILL',
    });
    const stderr = child.stderr.text();
    const result = await Promise.race([hello.promise, child.exited]);
    if (result !== 'hello') throw new Error(`Observer exited ${result} before its WSS hello:\n${await stderr}`);
    child.kill('SIGTERM');
    const status = await child.exited;
    if (status !== 0) throw new Error(`Observer did not shut down cleanly (${status}):\n${await stderr}`);
    console.log('Observer sent an authenticated hello over trusted loopback WSS');
  } finally {
    await server.stop(true);
  }
} finally {
  await rm(home, { recursive: true });
}
