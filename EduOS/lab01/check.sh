#!/bin/bash
# 用法：bash EduOS/lab01/check.sh [demo|regression|all]
# 保留最近一次输出到 last-demo.log / last-regression.log，便于复盘。
set -eu
mode="${1:-all}"
case "$mode" in
    demo|regression|all) ;;
    *) echo "用法：bash EduOS/lab01/check.sh [demo|regression|all]" >&2; exit 2 ;;
esac
cd "$(dirname "$0")"

run_demo() {
    local log=last-demo.log
    if ! timeout 900 bash run.sh demo >"$log" 2>&1; then
        echo "Lab01 demo 运行失败，末尾输出：" >&2
        tail -40 "$log" >&2
        exit 1
    fi
    grep -q 'Lab01 OK' "$log" || { echo '缺少预期标记: Lab01 OK' >&2; tail -40 "$log" >&2; exit 1; }
    grep -q 'Lab01 isolation OK' "$log" || { echo '缺少预期标记: Lab01 isolation OK' >&2; tail -40 "$log" >&2; exit 1; }
    echo "Lab01 demo 通过（$log）"
}

run_regression() {
    local log=last-regression.log
    if ! timeout 1200 bash run.sh regression >"$log" 2>&1; then
        echo "Lab01 regression 运行失败，末尾输出：" >&2
        tail -40 "$log" >&2
        exit 1
    fi
    grep -q "Test trace_1 OK!" "$log" || {
        echo "缺少回归标记: Test trace_1 OK!" >&2
        tail -40 "$log" >&2
        exit 1
    }
    echo "Lab01 regression 通过（$log）"
}

case "$mode" in
    demo) run_demo ;;
    regression) run_regression ;;
    all) run_demo; run_regression ;;
esac
