# Lab03 进程调度

将此目录解压到 `~/Lab03`，在队伍原仓库的根目录执行一次：

```bash
bash ~/Lab03/apply.sh
```

脚本根据 Ch5 下是否有 `stride.html` 选择补丁，再用 `git apply --check` 检查。检查失败时保留原文件。无需手动叠加两个补丁，也不用再打之前的 Lab03 补丁。

- `base.patch` 对应原仓库 650777d，含小猫回放。
- `merged.patch` 对应合入 PR #1 后的 e6a298f，复用已有回放。

不改公共脚本，不执行提交或推送。已整合旧版 Lab03 的分支无需重复安装。若另有改动造成冲突，请保留报错，尤其留意 Ch5 调度器和实验文档。

从工程根目录分别运行 FIFO 和 Stride，保存串口日志。最后一条命令用浏览器打开回放页。

```bash
bash labs/lab03-scheduler/run.sh fifo > fifo.log
bash labs/lab03-scheduler/run.sh stride > stride.log
xdg-open tg-rcore-tutorial-ch5/stride.html
```

点击「导入日志」分别选择两份日志。见 `labs/lab03-scheduler/README.md` 和 `solutions/lab03/README.md`。

本包仅包含 Lab03。原有 Ch5 需要能编译运行。队内先前的 Ubuntu 实测环境另有 ecall 兼容修复，本补丁不修改系统调用库。
