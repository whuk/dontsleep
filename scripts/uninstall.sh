#!/bin/bash
# 앱을 끝내고 도우미와 설정을 모두 지운다. 관리자 암호를 묻는다.
set -uo pipefail
[ "$(id -u)" != 0 ] || { echo "sudo 없이 실행해 주세요. 필요할 때 암호를 묻습니다"; exit 64; }
label=com.dontsleep.helper
sleep_disabled() { ioreg -r -n IOPMrootDomain -d 1 | awk -F' = ' '/"SleepDisabled"/ { print $2; exit }'; }

sudo -v || exit 77
pkill -x dontsleep
rm -f "$HOME/Library/LaunchAgents/com.dontsleep.app.plist"
rm -rf "$HOME/Library/Application Support/dontsleep"

sudo launchctl bootout "system/$label" 2>/dev/null # 끝나면서 잠자기 설정을 되돌린다
for _ in 1 2 3 4 5 6 7 8 9 10; do
  pgrep -f "/Library/PrivilegedHelperTools/$label" >/dev/null || break
  sleep 1
done
# 도우미가 되돌리지 못하고 끝났다면 적어 둔 값으로 되돌린다.
if sudo test -e /var/db/dontsleep/held; then
  want=0 expected=No
  if [ "$(sudo cat /var/db/dontsleep/held)" = 1 ]; then want=1 expected=Yes; fi
  sudo pmset -a disablesleep "$want"
  sleep 1
  if [ "$(sleep_disabled)" != "$expected" ]; then
    echo "잠자기 설정을 되돌리지 못해 도우미를 지우지 않았습니다." >&2
    echo "이 명령을 실행한 뒤 다시 시도해 주세요: sudo pmset -a disablesleep $want" >&2
    exit 1
  fi
fi
sudo rm -rf /var/db/dontsleep
sudo rm -f "/Library/LaunchDaemons/$label.plist" "/Library/PrivilegedHelperTools/$label" \
  /var/run/dontsleep.sock /var/log/dontsleep-helper.log

echo "지웠습니다. dontsleep.app은 직접 휴지통에 넣어 주세요."
echo "시스템의 잠자기 방지: $(sleep_disabled) (No가 정상)"
