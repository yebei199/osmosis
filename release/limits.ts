// 桌面构建能用多少资源。依据是 2026-12-27 在 pc3(28 核、31 GiB)上的实测。
export const CONTAINER_NAME = "osmosis-release-build";

/**
 * 容器的内存上限,也是向 heavy-run 预留的数:两处取同一个值。
 *
 * 进程自己最多占 9.9 GiB(v0.7.0):bevy_pbr、ui、bevy_render 这几个最大的 crate 撞在一起编的时候。撞不撞得上看排程,
 * v0.6.0 那次没撞上,只有 6.8 GiB,照它定的 9 GiB 上限在 v0.7.0 编不动。取 14 GiB,留约四成余量;机器的重活预算是
 * 18.7 GiB,编的这几分钟里放不下另一个默认大小(9.3 GiB)的任务。贴着上限会怎样见 memory-guard.ts。
 */
export const MEMORY = "14G";

/** 28 核的三分之一,与 heavy-run 给共享任务的份额一致。cargo 按它定并行数,内存峰值也随它涨。 */
export const CPUS = 9;

/** 冷编 7 到 9 分钟;其余留给机器忙、网络慢的时候。只管容器,不含排队。 */
export const LIFETIME = "1h";

/** 冷编一份 2.1 GiB。依赖每大换一次最多再添这么多,攒到五份左右就清掉重来。 */
export const TARGET_CAP_MIB = 10_240;
