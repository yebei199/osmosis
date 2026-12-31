// 服务端测试要的 PostgreSQL 与 RustFS：每次 nextest 自己起一套，随机端口、临时目录，跑完就收。
// 由 .config/nextest.toml 的 setup 脚本调用。门禁里测试断网，连不到宿主机上现成的服务。
import { type ChildProcess, spawn, spawnSync } from 'node:child_process';
import {
  appendFileSync,
  existsSync,
  mkdtempSync,
  openSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

// 与 server/tests 里写死的凭据一致。
const ACCESS_KEY = 'devonly';
const SECRET_KEY = 'devonly-secret';
const START_LIMIT_MS = 60_000;

/** 起看守进程，等服务都答应了，把地址交给 nextest。 */
async function setup(): Promise<void> {
  const handover = process.env.NEXTEST_ENV;
  if (!handover) throw new Error('只给 nextest 的 setup 脚本用');
  // CI 上没有这两个程序，用它自己起好的那套默认地址。
  if (!installed('initdb') || !installed('rustfs')) return;

  const dir = mkdtempSync(join(tmpdir(), 'osmosis-services-'));
  const log = openSync(join(dir, 'log'), 'a');
  const keeper = spawn(
    process.execPath,
    [import.meta.filename, 'guard', dir, String(process.ppid)],
    { detached: true, stdio: ['ignore', log, log] },
  );
  keeper.unref();

  const ready = join(dir, 'ready');
  const deadline = Date.now() + START_LIMIT_MS;
  while (!existsSync(ready)) {
    if (keeper.exitCode !== null || Date.now() > deadline) {
      const why = readFileSync(join(dir, 'log'), 'utf8').slice(-4000);
      if (keeper.exitCode === null) keeper.kill('SIGTERM');
      throw new Error(`测试用的服务没起来:\n${why}`);
    }
    await sleep(50);
  }
  appendFileSync(handover, readFileSync(ready, 'utf8'));
}

/** 持有两个服务，直到 nextest(`owner`)退出或者自己被叫停。 */
async function guard(dir: string, owner: number): Promise<void> {
  const services: ChildProcess[] = [];
  let stopping = false;
  process.on('SIGTERM', () => {
    stopping = true;
  });
  try {
    const pgPort = await freePort();
    const s3Port = await freePort();
    services.push(startPostgres(dir, pgPort), startRustfs(dir, s3Port));
    const lost = () =>
      stopping || !alive(owner) || services.some((s) => s.exitCode !== null);

    const s3 = `http://127.0.0.1:${s3Port}`;
    await until(lost, () => pgReady(pgPort));
    run('createdb', ['-h', '127.0.0.1', '-p', `${pgPort}`, '-U', 'slint', 'osmosis']);
    // 桶先建好：几条测试同时建一个新桶，抢输的那几条会在桶还没建完时去写，得到 403 或 404。
    await until(lost, () => createBucket(`${s3}/osmosis-test`));

    const env = [
      `DATABASE_URL=postgres://slint:devonly@127.0.0.1:${pgPort}/osmosis`,
      `S3_ENDPOINT=${s3}`,
    ];
    writeFileSync(join(dir, 'ready.tmp'), `${env.join('\n')}\n`);
    renameSync(join(dir, 'ready.tmp'), join(dir, 'ready'));
    while (!lost()) await sleep(500);
  } finally {
    await Promise.all(services.map(stop));
    // 没起来的留着日志，给 setup 读完报错。
    if (existsSync(join(dir, 'ready'))) rmSync(dir, { recursive: true, force: true });
  }
}

function startPostgres(dir: string, port: number): ChildProcess {
  const data = join(dir, 'pg');
  run('initdb', ['-D', data, '-U', 'slint', '--auth=trust', '--locale=C.UTF-8', '--no-sync']);
  // 数据用完就扔，不必落盘；每条测试是一个进程、各开一个连接池，连接数要放宽。
  const settings = ['fsync=off', 'max_connections=400', 'listen_addresses=127.0.0.1'];
  return spawn(
    'postgres',
    ['-D', data, '-p', `${port}`, '-k', dir, ...settings.flatMap((s) => ['-c', s])],
    { stdio: ['ignore', 'inherit', 'inherit'] },
  );
}

function startRustfs(dir: string, port: number): ChildProcess {
  const data = join(dir, 's3');
  run('mkdir', ['-p', data]);
  return spawn('rustfs', [data], {
    stdio: ['ignore', 'inherit', 'inherit'],
    env: {
      ...process.env,
      RUSTFS_ADDRESS: `127.0.0.1:${port}`,
      RUSTFS_ACCESS_KEY: ACCESS_KEY,
      RUSTFS_SECRET_KEY: SECRET_KEY,
      RUSTFS_CONSOLE_ENABLE: 'false',
      RUSTFS_OBS_LOG_DIRECTORY: join(dir, 's3-log'),
    },
  });
}

/** 停一个服务并等它退出，免得删目录时它还在写。 */
async function stop(service: ChildProcess): Promise<void> {
  if (service.exitCode !== null || service.signalCode !== null) return;
  const gone = new Promise((done) => service.once('exit', done));
  service.kill('SIGINT');
  await Promise.race([gone, sleep(3000)]);
  service.kill('SIGKILL');
  await gone;
}

async function until(
  lost: () => boolean,
  ok: () => boolean,
): Promise<void> {
  for (;;) {
    if (lost()) throw new Error('等服务就绪时有一方先退出了');
    if (ok()) return;
    await sleep(50);
  }
}

const pgReady = (port: number): boolean =>
  spawnSync('pg_isready', ['-q', '-h', '127.0.0.1', '-p', `${port}`]).status === 0;

/** 建桶，桶名与 server/tests/objects.rs 一致。没建成就是服务还没就绪。 */
const createBucket = (url: string): boolean =>
  spawnSync('curl', [
    ...['-sf', '--noproxy', '*', '-X', 'PUT'],
    ...['--aws-sigv4', 'aws:amz:us-east-1:s3'],
    ...['--user', `${ACCESS_KEY}:${SECRET_KEY}`, url],
  ]).status === 0;

function run(program: string, args: string[]): void {
  const { status, stderr, error } = spawnSync(program, args, { encoding: 'utf8' });
  if (status !== 0) throw new Error(`${program} 失败: ${error ?? stderr}`);
}

const installed = (program: string): boolean =>
  spawnSync(program, ['--version']).status === 0;

function alive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

function freePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const probe = createServer();
    probe.once('error', reject);
    probe.listen(0, '127.0.0.1', () => {
      const address = probe.address();
      const port = typeof address === 'object' && address ? address.port : 0;
      probe.close(() => resolve(port));
    });
  });
}

const [mode, ...rest] = process.argv.slice(2);
if (mode === 'guard') await guard(rest[0] ?? '', Number(rest[1]));
else await setup();
