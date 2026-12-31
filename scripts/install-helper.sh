#!/bin/bash
# root로 실행: install-helper.sh <uid> <dontsleep-helper 경로>
# 앱의 "도우미 설치…" 메뉴가 관리자 암호를 받아 실행한다. 다시 실행해도 된다.
set -euo pipefail
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
umask 022

uid="${1:-}"
source="${2:-}"
label=com.dontsleep.helper
helper="/Library/PrivilegedHelperTools/$label"
plist="/Library/LaunchDaemons/$label.plist"

[[ "$uid" =~ ^[1-9][0-9]*$ ]] || { echo "사용자 번호가 올바르지 않습니다" >&2; exit 64; }
[ -f "$source" ] || { echo "도우미 파일이 없습니다" >&2; exit 66; }
[ "$(id -u)" = 0 ] || { echo "관리자 권한이 필요합니다" >&2; exit 77; }

launchctl bootout "system/$label" 2>/dev/null || true
for _ in 1 2 3 4 5 6 7 8 9 10; do
  launchctl print "system/$label" >/dev/null 2>&1 || break
  sleep 1
done

rm -f /var/run/dontsleep.sock # 비정상 종료로 남은 파일이 있으면 아래 확인이 틀린다

mkdir -p /Library/PrivilegedHelperTools
rm -f "$helper"
install -o root -g wheel -m 755 "$source" "$helper"

cat > "$plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>$label</string>
    <key>ProgramArguments</key>
    <array>
        <string>$helper</string>
        <string>--uid</string>
        <string>$uid</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
    <key>StandardErrorPath</key>
    <string>/var/log/dontsleep-helper.log</string>
</dict>
</plist>
PLIST
chown root:wheel "$plist"
chmod 644 "$plist"

launchctl enable "system/$label"
launchctl bootstrap system "$plist"
for _ in 1 2 3 4 5; do
  [ -S /var/run/dontsleep.sock ] && { echo "도우미를 설치했습니다"; exit 0; }
  sleep 1
done
echo "도우미가 시작되지 않았습니다. /var/log/dontsleep-helper.log를 확인해 주세요" >&2
exit 1
