# music/tests

`music` 模块按主题分出去的集成测试,由 `music/tests.rs` 以 `mod` 挂进来。
每个文件一条用户路径:`dispatch`(一条播放意图从按下到落地)、`group`(组里的点歌与控制,
#142)、`views`(浏览视图各存各的,#137 ④)、`grouping`(分组条与筛选,#160)、`radio`(电台)、
`daily`(日推)、`restore`(重启后接着上次)、`roster`(名册里的名字写到界面上)。

不放纯规则的单元测试 —— 那些贴着被测模块写;也不放跨 crate 的端到端,那在
仓库根的 `test/`。共用的窗口与 `Deck` 夹具在 `music/fixtures.rs`。

独奏控制的特征用例从 Slint 回调进入真实派发与执行体。Linux 健康播放器用例
在各自子进程使用独有 ALSA null 配置，边界只判控制状态与同步段检查点，
不证明下载、HTTP 落库、媒体时间或出声。
