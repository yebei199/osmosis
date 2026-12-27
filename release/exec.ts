// 起外部命令的三种方式。失败一律抛错,带上命令和退出码,调用方不必逐处检查。
import { spawnSync } from "node:child_process";

export type Result = { code: number; stdout: string; stderr: string };

function spawned(cmd: string[], stdio: "inherit" | "pipe", env?: NodeJS.ProcessEnv) {
  const [program = "", ...args] = cmd;
  const r = spawnSync(program, args, {
    encoding: "utf8",
    stdio: ["ignore", stdio, stdio],
    env: env ?? process.env,
    maxBuffer: 64 * 1024 * 1024,
  });
  if (r.error) throw new Error(`起不来 ${program}`, { cause: r.error });
  return r;
}

/** 失败由调用方判断时用。 */
export function attempt(cmd: string[]): Result {
  const r = spawned(cmd, "pipe");
  return { code: r.status ?? 1, stdout: r.stdout, stderr: r.stderr };
}

/** 取 stdout(去掉首尾空白)。 */
export function capture(cmd: string[], env?: NodeJS.ProcessEnv): string {
  const r = spawned(cmd, "pipe", env);
  if (r.status !== 0) throw new Error(`${cmd.join(" ")} 失败(${r.status ?? r.signal}):${r.stderr.trim()}`);
  return r.stdout.trim();
}

/** 输出直接给终端。 */
export function run(cmd: string[], env?: NodeJS.ProcessEnv): void {
  const r = spawned(cmd, "inherit", env);
  if (r.status !== 0) throw new Error(`${cmd.join(" ")} 失败(${r.status ?? r.signal})`);
}
