#!/bin/bash
# 덮개를 닫아도 맥이 깨어 있는지 확인하는 실험.
#   sudo bash scripts/lid-test.sh 10            잠자기 방지를 켜고 10분 시험
#   sudo bash scripts/lid-test.sh 3 --control   방지 없이 3분 비교 시험
#   bash scripts/lid-test.sh --summarize FILE   기록만 다시 요약
set -u

INTERVAL=5
MAX_GAP=20   # 기록이 이보다 오래 끊기면 잠든 것으로 본다(초)

summarize() {
  awk -F, -v max="$MAX_GAP" '
    NR == 1 { next }
    {
      n++
      if (n > 1 && $1 - prev > gap) gap = $1 - prev
      if ($2 == "Yes") { closed++; if ($3 == "ac") ac++; else batt++; if ($4 != "ok") bad++ }
      prev = $1
    }
    END {
      printf "기록 %d개, 덮개 닫힘 %d개 (전원 %d, 배터리 %d)\n", n, closed, ac, batt
      printf "가장 긴 끊김: %d초 / 덮개 닫힌 동안 네트워크 실패: %d회\n", gap, bad
      if (gap > max)      { print "결과: 잠들었음"; exit 1 }
      if (closed < 12)    { print "결과: 판정 불가 - 덮개를 1분 이상 닫아야 합니다"; exit 2 }
      if (bad * 10 > closed) { print "결과: 깨어 있었지만 네트워크가 불안정함"; exit 1 }
      print "결과: 깨어 있었음"
    }' "$1"
}

if [ "${1:-}" = "--summarize" ]; then summarize "$2"; exit $?; fi

minutes="${1:-10}"
mode="${2:-hold}"
case "$minutes" in ''|*[!0-9]*) echo "분 단위 숫자를 넣어 주세요"; exit 64;; esac
[ "$(uname)" = "Darwin" ] || { echo "맥 전용입니다"; exit 64; }
[ "$(id -u)" = 0 ] || { echo "sudo로 실행해 주세요"; exit 77; }

prop() { ioreg -r -n IOPMrootDomain -d 1 | awk -F' = ' -v k="\"$1\"" 'index($1, k) { print $2; exit }'; }

original="$(prop SleepDisabled)"
restore() {
  [ "$mode" = "--control" ] && return
  if [ "$original" = "Yes" ]; then pmset -a disablesleep 1; else pmset -a disablesleep 0; fi
  echo "잠자기 설정을 되돌렸습니다: SleepDisabled = $(prop SleepDisabled)"
}

log="$(cd "$(dirname "$0")/.." && pwd)/lid-test-$(date +%Y%m%d-%H%M%S).csv"
trap restore EXIT
trap 'exit 130' INT TERM HUP

if [ "$mode" != "--control" ]; then
  pmset -a disablesleep 1
  [ "$(prop SleepDisabled)" = "Yes" ] || { echo "잠자기 방지가 적용되지 않았습니다"; exit 1; }
  echo "잠자기 방지를 켰습니다."
fi
echo "지금 덮개를 닫고 ${minutes}분 뒤에 여세요. 기록: $log"
echo "강제로 끊겼다면 이 명령으로 되돌리세요: sudo pmset -a disablesleep 0"

echo "epoch,lid_closed,power,network" > "$log"
[ -n "${SUDO_UID:-}" ] && chown "$SUDO_UID:${SUDO_GID:-20}" "$log"
end=$(( $(date +%s) + minutes * 60 ))
record() {
  if pmset -g batt | grep -q "AC Power"; then power=ac; else power=battery; fi
  if ping -c 1 -t 2 1.1.1.1 >/dev/null 2>&1; then net=ok; else net=fail; fi
  echo "$(date +%s),$(prop AppleClamshellState),$power,$net" >> "$log"
}
while [ "$(date +%s)" -lt "$end" ]; do record; sleep "$INTERVAL"; done
record   # 자는 동안 시험 시간이 끝났어도 끊김이 기록되게 한다
summarize "$log"
