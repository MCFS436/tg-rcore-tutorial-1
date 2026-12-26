# Lab03 进程调度

`ch5_stride` 启动六个子进程，优先级从 5 到 10。优先级为 10 的进程会比优先级为 5 的进程多跑一倍吗？

## 运行

在仓库根目录运行。首次执行 `apply.sh` 会从 Ch5 复制实验所需的文件，在 `EduOS/lab03/kernel/` 内应用补丁。已生成该目录时跳过第一条。

```bash
bash EduOS/lab03/apply.sh
bash EduOS/lab03/run.sh fifo > fifo.log
bash EduOS/lab03/run.sh stride > stride.log
xdg-open EduOS/lab03/kernel/stride.html
```

页面刚打开时显示示例。点「导入日志」，选择 `fifo.log`。用「单步」看每次选中了哪个 PID，再导入 `stride.log` 做同样的观察。

## 对照

1. 等六个进程都开始运行，比较优先级 5 和 10 的调度次数。换一种策略后，次数之比有什么变化？
2. 在 Stride 回放中，记下同一进程连续两次被选中后的 stride 值。两次的差与优先级有什么关系？
3. 回放结束后，用一个进程的调度次数除以六个进程的总次数，核对页面上的占比。能据此算出它用了多少 CPU 时间吗？

## 练习

Ch5 在普通系统调用返回后把当前进程放回队尾。假设初始队列从前到后为 A、B，优先级分别为 5、10，初始 stride 都是 0。两个进程始终就绪。

写出 FIFO 和 Stride 前三次选中的进程。再看 [fetch 的实现](kernel/src/processor.rs)，如果把 FIFO 的 `pop_front()` 换成 `pop_back()`，谁会一直等下去？

[参考答案](solution.md)
