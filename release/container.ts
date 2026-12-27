// 起构建容器并等它编完。由 compile.ts 经 heavy-run 拉起,不直接用。
//
//   bun release/container.ts <镜像> <源码目录> <输出目录> <持有进程 PID>
//
// 容器带租约(container-lease):持有进程一死,或到了寿命,容器自己停掉并删除,不靠这里收尾。
import { spawn } from "node:child_process";
import { once } from "node:events";
import { join } from "node:path";
import { capture } from "./exec.ts";
import { CONTAINER_NAME, CPUS, LIFETIME, MEMORY, TARGET_CAP_MIB } from "./limits.ts";

const [image = "", src = "", out = "", holder = ""] = process.argv.slice(2);

const id = capture([
  "container-lease", "run",
  "--lifetime", LIFETIME, "--renew", "30s", "--holder", holder,
  // 固定名字:上一个还没退干净时起不了第二个,两边不会同时写 target 卷。
  "--name", CONTAINER_NAME,
  // swap 与内存同值即不许换出,和 heavy-run 的口径一致。
  "--memory", MEMORY, "--memory-swap", MEMORY,
  "--cpus", String(CPUS), "--cpu-shares", "128",
  "-v", `${src}:/src:ro`,
  "-v", `${out}:/out`,
  "-v", `${join(import.meta.dirname, "in-container.sh")}:/in-container.sh:ro`,
  "-v", "osmosis-release-cargo:/cache/cargo",
  "-v", "osmosis-release-target:/cache/target",
  "-e", `OSMOSIS_API_BASE=${process.env.OSMOSIS_API_BASE}`,
  "-e", `TARGET_CAP_MIB=${TARGET_CAP_MIB}`,
  "--", image, "bash", "/in-container.sh",
]);

const wait = spawn("docker", ["wait", id], { stdio: ["ignore", "pipe", "inherit"] });
let code = "";
wait.stdout.on("data", (chunk) => {
  code += chunk;
});
const logs = spawn("docker", ["logs", "--follow", id], { stdio: "inherit" });
await Promise.all([once(wait, "close"), once(logs, "close")]);

// 读不到退出码(容器在 wait 之前就没了)也算失败:没有证据说它成功。
if (code.trim() !== "0") {
  console.error(`容器退出码 ${code.trim() || "读不到"}。rustc 被 SIGKILL 就是撞了 ${MEMORY} 的内存上限(release/limits.ts)`);
  process.exitCode = 1;
}
