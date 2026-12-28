#!/usr/bin/env bun
// release/release.ts 的回归检查。假的 gh / docker / heavy-run / container-lease 顶在 PATH 前面,
// 远端是本地裸仓库。不连网、不编译,十几秒跑完。任何一条不成立就非零退出。
//
//   bun test/release.ts
//
// 覆盖:从零发一版、草稿接着传、已公开且一致就不动、不一致就停、产物校验不过不发布、版本对不上不编、
// 没有说明文件不发、镜像失败或等不到照发、没提交的改动不进产物、中途挪 tag 不公开、内存贴着上限就停。
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { guardMemory } from "../release/memory-guard.ts";

const root = resolve(import.meta.dirname, "..");
const work = mkdtempSync(join(tmpdir(), "osmosis-release-test-"));
process.on("exit", () => rmSync(work, { recursive: true, force: true }));

const TAG = "v7.8.9";
const API = "https://api.example.invalid";
const DIGEST = `sha256:${"a".repeat(64)}`;
const MODEL = "weights";
const MODEL_HASH = createHash("sha256").update(MODEL).digest("hex");
const GOOD_BINARY = `\0${API}\0Slint MCP server listening on http://\0MainWindow\0${MODEL}\0`;
const ASSETS = ["osmosis-desktop-x86_64-linux.zst", "io.github.osmosis.desktop", "io.github.osmosis.svg", "sha256sums.txt"];

const APK = "osmosis-android-arm64-7.8.9.apk";
const CERT = "b".repeat(64);

type FakeRelease = { isDraft: boolean; assets: { name: string; state: string; digest: string }[]; notes: string };
type World = {
  canWrite: boolean;
  cert: string;
  release: FakeRelease | null;
  run: { databaseId: number; status: string; conclusion: string; url: string } | null;
  digestNote: string;
  binary: string;
  buildExit: number;
  corruptUploads: boolean;
  viewError: string;
  moveTagTo: string;
  /** GitHub 上那份权重的内容,空的就是没有。 */
  model: string;
};

// ---- 假命令:都读写同一份 world.json,调用逐条记进 calls ----

const fake = (body: string) => `#!/usr/bin/env bun
const fs = require("node:fs"), path = require("node:path"), crypto = require("node:crypto");
const args = process.argv.slice(2);
const here = process.env.FAKE_DIR;
fs.appendFileSync(here + "/calls", path.basename(process.argv[1]) + " " + args.join(" ") + "\\n");
const world = JSON.parse(fs.readFileSync(here + "/world.json", "utf8"));
const save = () => fs.writeFileSync(here + "/world.json", JSON.stringify(world));
const after = (flag) => args[args.indexOf(flag) + 1];
const die = (message, code = 1) => { console.error(message); process.exit(code); };
${body}
`;

const FAKES: Record<string, string> = {
  "nix-shell": fake(`
if (process.env.OSMOSIS_API_BASE !== "${API}") die("线上地址不对");
fs.mkdirSync("dist", { recursive: true });
fs.writeFileSync("dist/osmosis-debug.apk", fs.readFileSync("marker"));`),
  nix: fake(`console.log("V2 Signer: certificate SHA-256 digest: " + world.cert);`),
  gh: fake(`
const sub = args.slice(0, 2).join(" ");
if (args[0] === "api") console.log(world.canWrite);
else if (sub === "release view" && args[2] === "--json") console.log("v7.8.8");
else if (sub === "release view") {
  if (world.viewError) die(world.viewError);
  if (!world.release) die("release not found");
  console.log(JSON.stringify(world.release));
} else if (sub === "release create") {
  world.release = { isDraft: args.includes("--draft"), assets: [], notes: "" }; save();
} else if (sub === "release upload") {
  for (const file of args.slice(3).filter((a) => !a.startsWith("--"))) {
    const name = path.basename(file);
    const hash = crypto.createHash("sha256").update(fs.readFileSync(file)).digest("hex");
    world.release.assets = world.release.assets.filter((a) => a.name !== name);
    world.release.assets.push({ name, state: "uploaded", digest: "sha256:" + (world.corruptUploads ? "bad" : hash) });
    fs.copyFileSync(file, here + "/uploaded-" + name);
  }
  save();
} else if (sub === "release download") process.stdout.write(fs.readFileSync(here + "/uploaded-" + after("--pattern")));
else if (sub === "release edit") {
  world.release.notes = fs.readFileSync(after("--notes-file"), "utf8");
  if (args.includes("--draft=false")) world.release.isDraft = false;
  save();
} else if (sub === "run list") console.log(JSON.stringify(world.run ? [world.run] : []));
else if (sub === "run download") fs.writeFileSync(after("--dir") + "/digest-note.txt", world.digestNote);
else die("假 gh 不认识:" + args.join(" "), 2);`),
  docker: fake(`
if (args[0] === "wait") console.log(world.buildExit);
else if (args[0] !== "build" && args[0] !== "logs") die("假 docker 不认识:" + args.join(" "), 2);`),
  curl: fake(`
if (!world.model) die("curl: (22) 404", 22);
fs.writeFileSync(after("-o"), world.model);`),
  "heavy-run": fake(`
const cmd = args.slice(args.indexOf("--") + 1);
process.exit(require("node:child_process").spawnSync(cmd[0], cmd.slice(1), { stdio: "inherit" }).status);`),
  // 容器"编译"的结果就是 world.binary,外加源码里 marker 的内容:用来看编的是哪一份源码。
  "container-lease": fake(`
const mount = (to) => args.find((a) => a.endsWith(":" + to) || a.endsWith(":" + to + ":ro")).split(":")[0];
if (world.buildExit === 0) {
  fs.writeFileSync(mount("/out") + "/osmosis-desktop", world.binary + fs.readFileSync(mount("/src") + "/marker", "utf8"));
  fs.writeFileSync(mount("/out") + "/stats.json", '{"seconds":61,"memoryPeakBytes":1073741824,"targetMiB":2048}');
}
if (world.moveTagTo)
  require("node:child_process").execFileSync("git", ["-C", process.env.RELEASE_GIT_URL, "update-ref", "refs/tags/${TAG}", world.moveTagTo]);
console.log("container-id");`),
};

// ---- 每个用例一套新的远端、说明文件和 GitHub ----

const gitEnv = { ...process.env, GIT_CONFIG_GLOBAL: "/dev/null", GIT_CONFIG_SYSTEM: "/dev/null" };
for (const name of ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"]) delete (gitEnv as NodeJS.ProcessEnv)[name];

function sh(cmd: string[], cwd: string): string {
  const [program = "", ...args] = cmd;
  const r = spawnSync(program, args, { cwd, encoding: "utf8", env: gitEnv });
  if (r.status !== 0) throw new Error(`${cmd.join(" ")}:${r.stderr}`);
  return r.stdout.trim();
}

class Case {
  readonly dir: string;
  readonly repo: string;
  readonly commit: string;

  constructor(world: Partial<World> = {}, version = TAG.slice(1)) {
    this.dir = mkdtempSync(join(work, "case-"));
    this.repo = join(this.dir, "repo");
    // 脚本从自己所在目录找说明文件与 Dockerfile,所以整个 release/ 拷进假仓库里跑。
    mkdirSync(join(this.repo, "assets"), { recursive: true });
    sh(["cp", "-r", join(root, "release"), this.repo], root);
    writeFileSync(join(this.repo, "Cargo.toml"), `[workspace]\nmembers = []\n\n[workspace.package]\nedition = "2024"\nversion = "${version}"\n\n[workspace.dependencies]\nserde = { version = "1" }\n`);
    writeFileSync(join(this.repo, "rust-toolchain.toml"), '[toolchain]\nchannel = "nightly-2000-01-01"\n');
    writeFileSync(join(this.repo, "assets/io.github.osmosis.desktop"), "desktop");
    writeFileSync(join(this.repo, "assets/io.github.osmosis.svg"), "svg");
    mkdirSync(join(this.repo, "crates/audio"), { recursive: true });
    writeFileSync(join(this.repo, "crates/audio/beat-model.sha256"), `${MODEL_HASH}  beat.onnx\n`);
    writeFileSync(join(this.repo, "marker"), "committed");
    sh(["git", "init", "-q", "-b", "master"], this.repo);
    sh(["git", "add", "-A"], this.repo);
    this.commitAll("init");
    this.commit = sh(["git", "rev-parse", "HEAD"], this.repo);
    // 附注 tag:它自己的对象 id 不是提交,脚本得剥开。
    sh(["git", "-c", "user.name=t", "-c", "user.email=t@t", "tag", "-a", TAG, "-m", TAG], this.repo);
    sh(["git", "clone", "-q", "--bare", this.repo, join(this.dir, "origin.git")], this.dir);
    writeFileSync(join(this.repo, "release", `${TAG}.md`), `# ${TAG}\n\n这一版的说明\n`);
    this.world = {
      cert: CERT, canWrite: true, release: null, digestNote: `server-image-digest=${DIGEST}\n\nghcr.io/x/y@${DIGEST}\n`,
      run: { databaseId: 1, status: "completed", conclusion: "success", url: "https://run.invalid/1" },
      binary: GOOD_BINARY, buildExit: 0, corruptUploads: false, viewError: "", moveTagTo: "", model: MODEL, ...world,
    };
  }

  commitAll(message: string): void {
    sh(["git", "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qam", message], this.repo);
  }
  get world(): World {
    return JSON.parse(readFileSync(join(this.dir, "world.json"), "utf8"));
  }
  set world(value: World) {
    writeFileSync(join(this.dir, "world.json"), JSON.stringify(value));
  }
  change(part: Partial<World>): void {
    this.world = { ...this.world, ...part };
  }

  run(command = "publish", tag = TAG): { ok: boolean; output: string; calls: string } {
    writeFileSync(join(this.dir, "calls"), "");
    const r = spawnSync("bun", [join(this.repo, "release/release.ts"), command, tag], {
      cwd: this.repo,
      encoding: "utf8",
      env: {
        ...gitEnv,
        PATH: `${join(work, "bin")}:${process.env.PATH}`,
        FAKE_DIR: this.dir,
        XDG_CACHE_HOME: join(this.dir, "cache"),
        RELEASE_GIT_URL: join(this.dir, "origin.git"),
        RELEASE_DIR: join(this.dir, "out"),
        RELEASE_IMAGE_WAIT_SECONDS: "0",
        GH_REPO: "o/r",
        RELEASE_CERT_SHA256: CERT,
        RELEASE_KEYSTORE: join(this.repo, "marker"),
        OSMOSIS_API_BASE: API,
      },
    });
    return { ok: r.status === 0, output: r.stdout + r.stderr, calls: readFileSync(join(this.dir, "calls"), "utf8") };
  }
}

let failures = 0;
function check(what: string, ok: boolean, detail = ""): void {
  console.log(`${ok ? "ok  " : "FAIL"}   ${what}`);
  if (ok) return;
  failures++;
  if (detail) console.log(detail.replace(/^/gm, "       "));
}

const COMPILED = "container-lease run";
/** 改动 Release 的那些调用,按先后。 */
const releaseWrites = (calls: string) =>
  calls.split("\n").filter((line) => ["create", "upload", "edit"].some((verb) => line.startsWith(`gh release ${verb} `)));
const isPublic = (c: Case) => c.world.release?.isDraft === false;
const uploadedHash = (c: Case, name: string) =>
  createHash("sha256").update(readFileSync(join(c.dir, `uploaded-${name}`))).digest("hex");

mkdirSync(join(work, "bin"));
for (const [name, body] of Object.entries(FAKES)) {
  writeFileSync(join(work, "bin", name), body);
  chmodSync(join(work, "bin", name), 0o755);
}

{
  console.log("从零发一版");
  const c = new Case();
  writeFileSync(join(c.repo, "marker"), "uncommitted");
  const r = c.run();
  check("成功并公开", r.ok && isPublic(c), r.output);
  check("公开的正好是六份资产", c.world.release?.assets.map((a) => a.name).sort().join() === [...ASSETS, APK, APK + ".sha256"].sort().join());
  check("APK 来自同一提交", readFileSync(join(c.dir, "uploaded-" + APK), "utf8") === "committed");
  check("APK 独立校验文件", readFileSync(join(c.dir, "uploaded-" + APK + ".sha256"), "utf8") ===
    `${uploadedHash(c, APK)}  ${APK}\n`);
  const sums = readFileSync(join(c.dir, "uploaded-sha256sums.txt"), "utf8");
  check(
    "sha256sums.txt 的格式与顺序不变",
    sums === ASSETS.slice(0, 3).map((n) => `${uploadedHash(c, n)}  ${n}\n`).join(""),
    sums,
  );
  const binary = spawnSync("zstd", ["-dc", join(c.dir, `uploaded-${ASSETS[0]}`)], { encoding: "utf8" }).stdout;
  check("编的是 tag 上的源码,没带进没提交的改动", binary === `${GOOD_BINARY}committed`);
  const notes = c.world.release?.notes ?? "";
  check(
    "说明 = 文件正文 + 比较链接 + 镜像 digest",
    notes.startsWith(`# ${TAG}\n\n这一版的说明\n`) && notes.includes("/compare/v7.8.8...v7.8.9") && notes.includes(`@${DIGEST}`),
    notes,
  );
  const order = releaseWrites(r.calls).map((l) => l.split(" ")[2]);
  check("先草稿、再传、最后公开", order.join() === "create,upload,edit" && /release create .*--draft/.test(r.calls), r.calls);
  check("容器有内存、CPU 上限,与 heavy-run 预留同值", (() => {
    const reserved = /^heavy-run --mem (\S+)/m.exec(r.calls)?.[1];
    return !!reserved && r.calls.includes(`--memory ${reserved} --memory-swap ${reserved} --cpus `);
  })(), r.calls);
  check("结尾汇总有哈希与 digest", r.output.includes(uploadedHash(c, "sha256sums.txt")) && r.output.includes(DIGEST), r.output);

  console.log("已公开且一致:再跑什么都不做");
  const before = JSON.stringify(c.world);
  const again = c.run();
  check("成功", again.ok, again.output);
  check("没编也没改 Release", !again.calls.includes(COMPILED) && JSON.stringify(c.world) === before, again.calls);
  rmSync(join(c.dir, "out"), { recursive: true });
  const elsewhere = c.run();
  check("本机没有产物时照样认得出一致,不重编", elsewhere.ok && !elsewhere.calls.includes(COMPILED), elsewhere.output);

  console.log("已公开但对不上:停下,不覆盖");
  const release = c.world.release as FakeRelease;
  c.change({ release: { ...release, assets: release.assets.map((a) => (a.name.endsWith(".svg") ? { ...a, digest: "sha256:0" } : a)) } });
  const tampered = c.run();
  check("报错并点名资产", !tampered.ok && tampered.output.includes("io.github.osmosis.svg"), tampered.output);
  check("没动 Release", releaseWrites(tampered.calls).length === 0, tampered.calls);
  for (const missing of [APK, APK + ".sha256"]) {
    c.change({ release: { ...release, assets: release.assets.filter((a) => a.name !== missing) } });
    const incomplete = c.run();
    check(`已公开缺 ${missing} 不能报成功`, !incomplete.ok && !releaseWrites(incomplete.calls).length);
  }
  c.change({ release: { ...release, assets: release.assets.slice(0, 2) } });
  const lacking = c.run();
  check("缺资产也停", !lacking.ok && releaseWrites(lacking.calls).length === 0, lacking.output);
}

{
  const c = new Case({ cert: "f".repeat(64) });
  const r = c.run();
  check("APK 签名不对不发布", !r.ok && r.output.includes("签名证书") && !releaseWrites(r.calls).length, r.output);
}

{
  console.log("上传后读回来不对:留在草稿,重跑接着传");
  const c = new Case({ corruptUploads: true });
  const r = c.run();
  check("报错,没公开", !r.ok && c.world.release?.isDraft === true, r.output);
  const world = c.world;
  const good = `sha256:${uploadedHash(c, "io.github.osmosis.svg")}`;
  c.change({
    corruptUploads: false,
    release: {
      ...(world.release as FakeRelease),
      assets: (world.release as FakeRelease).assets
        // svg 传完了;desktop 哈希对但 GitHub 说没收完,得重传。
        .map((a) => (a.name === "io.github.osmosis.svg" ? { ...a, digest: good } : a))
        .map((a) => a.name === "io.github.osmosis.desktop"
          ? { ...a, state: "starter", digest: `sha256:${uploadedHash(c, a.name)}` } : a),
    },
  });
  const again = c.run();
  check("重跑成功并公开", again.ok && isPublic(c), again.output);
  check("沿用上次编好的,不重编", !again.calls.includes(COMPILED));
  const upload = again.calls.split("\n").find((l) => l.startsWith("gh release upload")) ?? "";
  check("只补没传好的", !upload.includes(".svg") && upload.includes(".desktop") && upload.includes(".zst"), upload);
  check("没有再建一份", !again.calls.includes("gh release create"));
}

const BAD_BINARIES: [string, string, string][] = [
  ["没烘线上地址", GOOD_BINARY.replace(API, ""), "地址"],
  ["混进了本机地址", `${GOOD_BINARY}http://127.0.0.1:3000`, "地址"],
  ["没编进 MCP", GOOD_BINARY.replace("Slint MCP server listening on http://", ""), "MCP"],
  ["没嵌调试信息", GOOD_BINARY.replace("MainWindow", ""), "调试信息"],
  ["没编进权重", GOOD_BINARY.replace(MODEL, ""), "权重"],
];
for (const [name, binary, message] of BAD_BINARIES) {
  console.log(`产物校验:${name}`);
  const c = new Case({ binary });
  const r = c.run();
  check("报错,一个字节都没传", !r.ok && r.output.includes(message) && c.world.release === null, r.output);
  check("没留下可被沿用的产物", !existsSync(join(c.dir, "out", TAG)));
}

const REFUSALS: [string, () => Case, string][] = [
  ["版本对不上", () => new Case({}, "7.8.8"), "7.8.8"],
  ["gh 账号不能写", () => new Case({ canWrite: false }), "不能写"],
  ["查 Release 时断网,不当成没有", () => new Case({ viewError: "error connecting to api.github.com" }), "error connecting"],
  ["没有说明文件", () => {
    const c = new Case();
    rmSync(join(c.repo, "release", `${TAG}.md`));
    return c;
  }, `release/${TAG}.md`],
  ["远端没有这个 tag", () => {
    const c = new Case();
    sh(["git", "-C", join(c.dir, "origin.git"), "tag", "-d", TAG], c.dir);
    return c;
  }, "远端没有"],
];
for (const [name, make, message] of REFUSALS) {
  console.log(`开编之前就停:${name}`);
  const c = make();
  const r = c.run();
  check("报错,没编没建 Release", !r.ok && r.output.includes(message) && !r.calls.includes(COMPILED) && c.world.release === null, r.output);
}

{
  console.log("听拍子的权重");
  const c = new Case();
  const r = c.run("build");
  const called = (...parts: string[]) => r.calls.split("\n").some((line) => parts.every((part) => line.includes(part)));
  check("没有就按钉住的名字下", r.ok && called("curl ", "/o/r/releases/download/beat-model/beat.onnx"), r.calls);
  check("交给了容器", called(".onnx:/beat-model.onnx:ro ", "OSMOSIS_BEAT_MODEL=/beat-model.onnx"), r.calls);
  rmSync(join(c.dir, "out"), { recursive: true });
  const again = c.run("build");
  check("下过就不再下", again.ok && !again.calls.includes("curl "), again.calls);
  for (const [what, model] of [["下不到", ""], ["内容对不上哈希", "tampered"]] as const) {
    const bad = new Case({ model });
    const refused = bad.run("build");
    check(`${what}:停下,不编`, !refused.ok && !refused.calls.includes(COMPILED), refused.output);
  }
}

{
  console.log("编译失败");
  const c = new Case({ buildExit: 101 });
  const r = c.run();
  check("报错,没建 Release", !r.ok && c.world.release === null, r.output);
}

{
  console.log("编译期间 tag 被挪走");
  const c = new Case();
  writeFileSync(join(c.repo, "marker"), "moved");
  c.commitAll("next");
  sh(["git", "push", "-q", join(c.dir, "origin.git"), "master"], c.repo);
  c.change({ moveTagTo: sh(["git", "rev-parse", "HEAD"], c.repo) });
  const r = c.run();
  check("报错,留在草稿", !r.ok && r.output.includes("挪到") && c.world.release?.isDraft === true, r.output);
  const again = c.run();
  const binary = spawnSync("zstd", ["-dc", join(c.dir, `uploaded-${ASSETS[0]}`)], { encoding: "utf8" }).stdout;
  check("重跑按新提交重编,替掉草稿上旧的", again.ok && isPublic(c) && binary.endsWith("moved"), again.output);
}

const run = { databaseId: 1, status: "completed", conclusion: "success", url: "https://run.invalid/1" };
const MISSING_IMAGES: [string, Partial<World>][] = [
  ["构建失败", { run: { ...run, conclusion: "failure" } }],
  ["等不到", { run: { ...run, status: "in_progress", conclusion: "" } }],
  ["digest 是空的", { digestNote: "server-image-digest=\n\nghcr.io/x/y@\n" }],
];
for (const [name, world] of MISSING_IMAGES) {
  console.log(`服务端镜像:${name}`);
  const c = new Case(world);
  const r = c.run();
  check("桌面照发,说明写明缺席并指向那次 run",
    r.ok && isPublic(c) && !!c.world.release?.notes.includes("服务端镜像缺席") && c.world.release.notes.includes(run.url), r.output);
}

{
  console.log("只编不发");
  const c = new Case({ canWrite: false });
  rmSync(join(c.repo, "release", `${TAG}.md`));
  const r = c.run("build");
  check("成功,四份产物齐", r.ok && ASSETS.every((n) => existsSync(join(c.dir, "out", TAG, n))), r.output);
  check("完全没碰 GitHub", !r.calls.includes("gh "), r.calls);
}

{
  console.log("内存看门");
  /** 依次给出这些进程内存(上限 100),读完停在最后一个;返回停过几次、见过的最大值。 */
  const watch = async (shares: (number | undefined)[]) => {
    let at = 0;
    let stops = 0;
    const read = () => {
      const anon = shares[Math.min(at++, shares.length - 1)];
      return anon === undefined ? "" : `anon ${anon}\nfile 3\nanon_thp 7\n100\n`;
    };
    const guard = guardMemory(read, () => stops++, 1);
    while (stops === 0 && at < shares.length + 20) await new Promise((done) => setTimeout(done, 1));
    // 多等一会儿,停过之后不该再停第二次
    await new Promise((done) => setTimeout(done, 20));
    guard.end();
    return { stops, peak: guard.peak() };
  };
  const stuck = await watch([50, 96]);
  check("贴着上限不降:停一次", stuck.stops === 1 && stuck.peak === 96, JSON.stringify(stuck));
  const dips = await watch([96, 96, 96, 96, 96, 80, 96, 96, 96, 96, 96, 80]);
  check("中间降下来过就重新数", dips.stops === 0 && dips.peak === 96, JSON.stringify(dips));
  check("读不出来不当成满", (await watch([undefined])).stops === 0);
}

console.log(failures === 0 ? "==> 全部通过" : `==> ${failures} 处失败`);
process.exitCode = failures === 0 ? 0 : 1;
