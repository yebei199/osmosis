// 要发的那个 tag:它在远端指向哪个提交、版本对不对,以及一份干净的源码。
import { mkdirSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { capture, run } from "./exec.ts";

export type Source = { tag: string; version: string; commit: string; dir: string; toolchain: string };

const url = () => process.env.RELEASE_GIT_URL ?? `https://github.com/${process.env.GH_REPO}.git`;

// 从钩子里跑时这几个变量指着别的仓库,会让下面的 checkout -f 和 clean 落到那边去。
function gitEnv(): NodeJS.ProcessEnv {
  const { GIT_DIR: _d, GIT_WORK_TREE: _w, GIT_INDEX_FILE: _i, ...env } = process.env;
  // 连接僵住时断开报错,而不是一直等。
  return { ...env, GIT_HTTP_LOW_SPEED_LIMIT: "1000", GIT_HTTP_LOW_SPEED_TIME: "30" };
}

/** 远端上这个 tag 指向的提交。附注 tag 取剥开后的那个(`^{}` 行)。 */
export function remoteCommit(tag: string): string {
  const ref = `refs/tags/${tag}`;
  const lines = capture(["git", "ls-remote", url(), ref, `${ref}^{}`], gitEnv())
    .split("\n")
    .filter(Boolean)
    .map((line) => line.split("\t"));
  const commit = (lines.find(([, name]) => name === `${ref}^{}`) ?? lines[0])?.[0];
  if (!commit) throw new Error(`远端没有 ${tag} 这个 tag,先推 tag`);
  return commit;
}

/** TOML 里 `[table]` 下的一个字符串值。只认 `key = "value"` 这一种写法,认不出就报错。 */
function tomlString(text: string, table: string, key: string): string {
  const lines = text.split("\n").map((line) => line.trim());
  const body = lines.slice(lines.indexOf(`[${table}]`) + 1);
  const end = body.findIndex((line) => line.startsWith("["));
  const entry = body.slice(0, end < 0 ? undefined : end).find((line) => line.split("=")[0]?.trim() === key);
  const value = entry?.split('"')[1];
  if (!lines.includes(`[${table}]`) || !value) throw new Error(`读不出 [${table}] 的 ${key}`);
  return value;
}

/**
 * 取 tag 的源码到专用目录。主检出里常有没提交的改动,不从那里编。
 *
 * 同一个目录反复 checkout,而不是每次导出一份新的:git 只重写变了的文件,cargo 靠 mtime 判断要不要
 * 重编。导出的文件 mtime 是提交时间,可能比上次编译还早,改过的文件会被当成没改。
 */
export function fetchSource(tag: string): Source {
  const commit = remoteCommit(tag);
  const dir = join(process.env.XDG_CACHE_HOME ?? join(homedir(), ".cache"), "osmosis-release-desktop");
  const git = ["git", "-C", dir];
  mkdirSync(dir, { recursive: true });
  run(["git", "init", "-q", dir], gitEnv());
  run([...git, "fetch", "-q", "--force", "--depth=1", "--no-tags", url(), `refs/tags/${tag}`], gitEnv());

  const show = (path: string) => capture([...git, "show", `${commit}:${path}`], gitEnv());
  const version = tomlString(show("Cargo.toml"), "workspace.package", "version");
  if (`v${version}` !== tag) throw new Error(`${tag} 那个提交里 Cargo.toml 的版本是 ${version},对不上`);
  const toolchain = tomlString(show("rust-toolchain.toml"), "toolchain", "channel");

  run([...git, "checkout", "-q", "-f", "--detach", commit], gitEnv());
  run([...git, "clean", "-q", "-ffdx"], gitEnv());
  return { tag, version, commit, dir, toolchain };
}
