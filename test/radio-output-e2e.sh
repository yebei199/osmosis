#!/usr/bin/env bash
# #174:真实电台起播后点 pc1 输出。只在单账号的隔离开发库造损坏引用。
# direct:切输出请求自己恢复;recovered:重入册先恢复空组,再开电台并切输出。
# 必填 ACCOUNT_ID/ME/TARGET/TARGET_PORT/TARGET_LOG/PG_CONTAINER;recovered 还要 RESTART。
# 桌面源另设 SOURCE_LOG;安卓源设 ANDROID_SERIAL。运行前应用已登录。
set -euo pipefail
MODE="${1:?用法: $0 direct|recovered|idle}"
PORT="${PORT:-8091}"
: "${ACCOUNT_ID:?要隔离测试账号 ID}" "${ME:?要源设备 ID}" "${TARGET:?要 pc1 设备 ID}"
: "${TARGET_PORT:?要 pc1 MCP 端口}" "${TARGET_LOG:?要 pc1 播放器日志}"
: "${PG_CONTAINER:?要本轮独立 Postgres 容器}"
: "${SOURCE_LOG:?要源实例日志}" "${SERVER_LOG:?要服务端日志}"
[[ "$PG_CONTAINER" == osmosis-174-* && "$ACCOUNT_ID" =~ ^[0-9]+$ ]] || exit 2
[[ "$ME" =~ ^[A-Za-z0-9_-]+$ && "$TARGET" =~ ^[A-Za-z0-9_-]+$ && "$ME" != "$TARGET" ]] || exit 2
case "$MODE" in
 direct) ;;
 recovered) : "${RESTART:?要重启源实例的命令}" ;;
 idle) : "${RESTART:?要重启源实例的命令}" "${RESTART_TARGET:?要重启目标实例的命令}" ;;
 *) exit 2 ;;
esac

sql() { docker exec "$PG_CONTAINER" psql -U slint -d osmosis -v ON_ERROR_STOP=1 -Atc "$1"; }
[ "$(sql "SELECT count(*) FROM accounts;")" = 1 ] || { echo "拒绝在非单账号测试库造数" >&2; exit 2; }
[ "$(sql "SELECT count(*) FROM accounts WHERE id = $ACCOUNT_ID;")" = 1 ] || exit 2

call() {
 curl --fail --silent --show-error --max-time 10 -X POST "http://127.0.0.1:${CALL_PORT:-$PORT}/mcp" \
  -H 'Content-Type: application/json' -H 'Accept: application/json, text/event-stream' \
  -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"$1\",\"arguments\":$2}}" \
 | python3 -c 'import json,sys; r=json.load(sys.stdin)["result"]; assert not r.get("isError"), r; print(r["content"][0]["text"])'
}

# 一级目的地(MEO-1876)按全名点过去:宽版式在侧栏,紧凑版式在底栏或「更多」面板里。
nav_labelled() {
  local hs h
  hs=$(call query_element_descendants "{\"elementHandle\":$root,\"findAll\":true,\"queryStack\":[{\"matchElementId\":\"$1\"}]}")
  for h in $(echo "$hs" | python3 -c 'import json,sys; [print(json.dumps(h, separators=(",",":"))) for h in json.load(sys.stdin).get("elementHandles") or []]'); do
    if [ "$(call get_element_properties "{\"elementHandle\":$h}" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("accessibleLabel") or "")')" = "$2" ]; then
      echo "$h"; return
    fi
  done
}
go_to() {
  local h
  h=$(nav_labelled SideNavRow::touch "$1")
  [ -n "$h" ] || h=$(nav_labelled NavItem::touch "$1")
  if [ -z "$h" ]; then
    h=$(nav_labelled NavItem::touch 更多)
    if [ -n "$h" ]; then
      call click_element "{\"elementHandle\":$h}" >/dev/null
      sleep 1
      h=$(nav_labelled MorePanel::item "$1")
    fi
  fi
  [ -n "$h" ] || { echo "找不到目的地「$1」" >&2; exit 1; }
  call click_element "{\"elementHandle\":$h}" >/dev/null
}
refresh() {
 win=$(call list_windows '{}' | python3 -c 'import json,sys; print(json.dumps(json.load(sys.stdin)["windowHandles"][0]))')
 root=$(call get_window_properties "{\"windowHandle\":$win}" | python3 -c 'import json,sys; print(json.dumps(json.load(sys.stdin)["rootElementHandle"]))')
}
nth() {
 call query_element_descendants "{\"elementHandle\":$root,\"findAll\":true,\"queryStack\":[{\"matchElementId\":\"$1\"}]}" \
 | python3 -c "import json,sys; hs=json.load(sys.stdin).get('elementHandles') or []; print(json.dumps(hs[${2:-0}]) if len(hs) > ${2:-0} else '')"
}
labelled() {
 local hs h label
 hs=$(call query_element_descendants "{\"elementHandle\":$root,\"findAll\":true,\"queryStack\":[{\"matchElementId\":\"$1\"}]}")
 for h in $(echo "$hs" | python3 -c 'import json,sys; [print(json.dumps(h,separators=(",",":"))) for h in json.load(sys.stdin).get("elementHandles") or []]'); do
  label=$(call get_element_properties "{\"elementHandle\":$h}" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("accessibleLabel") or "")')
  if [ "$label" = "$2" ] || [[ "$2" = "输出到 pc1" && "$label" == "输出到 pc1 #"* ]]; then
   echo "$h"; return
  fi
 done
}
act() {
 [ -n "$1" ] || { echo "找不到用户入口" >&2; exit 1; }
 call invoke_accessibility_action "{\"elementHandle\":$1,\"action\":\"Default_\"}" >/dev/null
}
profile() {
 refresh
 go_to 个人
}
radio() {
 PORT="$PORT" PG_CONTAINER="$PG_CONTAINER" ADB="adb -s ${ANDROID_SERIAL:-unused}" bash "$(dirname "$0")/radio-e2e.sh" fm
}
report() {
 sql "SELECT q.id || '|' || r.applied_revision || '|' || r.entry_id || '|' || r.position_ms
 FROM play_queues q JOIN play_queue_reports r ON r.queue_id=q.id
 WHERE q.account_id=$ACCOUNT_ID AND q.device_id='$ME' AND r.play_state='playing'
 ORDER BY r.reported_at DESC LIMIT 1;"
}
position_ms() {
 printf '%s' "$1" | python3 -c '
import re,sys
m=re.search(r"位置 ([0-9.]+)(ns|µs|ms|s), 放空 false",sys.stdin.read())
assert m, "不能解析播放器位置"
print(round(float(m[1])*{"ns":0.000001,"µs":0.001,"ms":1,"s":1000}[m[2]]))
'
}
title_on() {
 local root win h
 CALL_PORT=$1 refresh
 h=$(CALL_PORT=$1 nth "PlayerBar::title")
 CALL_PORT=$1 call get_element_properties "{\"elementHandle\":$h}" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("accessibleLabel") or "")'
}
android_progress() {
 local h raw duration
 [ "$(sql "SELECT NOT EXISTS(SELECT 1 FROM play_groups WHERE account_id=$ACCOUNT_ID AND '$ME'=ANY(members));")" = t ] || return 1
 duration=$(sql "SELECT duration_ms FROM play_queue_entries WHERE queue_id=$queue AND revision=$revision AND entry_id=$entry;")
 [[ "$duration" =~ ^[0-9]+$ ]] && [ "$duration" -gt 0 ] || return 1
 h=$(nth "PlayerBar::track") || return 1
 [ -n "$h" ] || return 1
 raw=$(mktemp "${EVIDENCE_DIR:-${TMPDIR:-/tmp}}/174-source-progress.XXXXXX")
 call get_element_tree "{\"elementHandle\":$h,\"maxElements\":30}" > "$raw" || return 1
 python3 - "$raw" "$duration" <<'PROGRESS'
import datetime,json,sys
from pathlib import Path
p=Path(sys.argv[1]); sample=json.loads(p.read_text()); elements=sample["elements"]
assert not sample["truncated"]
matches=[i for i,e in enumerate(elements) if any(t.get("id")=="ProgressBar::groove" for t in e["typeNamesAndIds"])]
assert len(matches)==1, "槽元素缺失或歧义"
i=matches[0]
groove=elements[i]; fill=elements[i+1]
assert any(t.get("typeName")=="Rectangle" for t in fill["typeNamesAndIds"])
fills=[e for e in elements if any(t.get("typeName")=="Rectangle" and not t.get("id") for t in e["typeNamesAndIds"]) and e["absolutePosition"]==groove["absolutePosition"] and e["size"]["height"]==groove["size"]["height"]]
assert len(fills)==1 and fills[0]==fill, "填充元素缺失或歧义"
width=groove["size"]["width"]; filled=fill["size"]["width"]
assert width>0 and 0<=filled<=width and fill["absolutePosition"]==groove["absolutePosition"]
sample["sampled_at"]=datetime.datetime.now(datetime.UTC).isoformat()
sample["duration_ms"]=int(sys.argv[2]); sample["position_ms"]=round(filled/width*int(sys.argv[2]))
p.write_text(json.dumps(sample,ensure_ascii=False)+"\n")
print(json.dumps({"position_ms":sample["position_ms"],"sampled_at":sample["sampled_at"],"raw":str(p)},ensure_ascii=False))
PROGRESS
}
fresh_progress() {
 local mark line previous=-1 current checkpoint_title
 local before after reference previous_reference='' previous_line='' previous_time='' sampled_at
 mark=$(wc -l < "$SOURCE_LOG")
 for _ in $(seq 1 60); do
  before=$(report)
  IFS='|' read -r queue revision entry _ <<< "$before"
  reference="$queue|$revision|$entry"
  if [ "$PORT" = 8090 ]; then
   line=$(android_progress) || return 1
  else
   line=$(tail -n "+$((mark+1))" "$SOURCE_LOG" | rg "自动续播轮询" | tail -1 || true)
  fi
  sampled_at=$(date -Iseconds)
  if [[ ( "$PORT" = 8090 || "$line" == *"放空 false"* ) && "$line" != "$previous_line" && "$queue" =~ ^[0-9]+$ && "$revision" =~ ^[0-9]+$ && "$entry" =~ ^[0-9]+$ ]]; then
   if [ "$PORT" = 8090 ]; then
    current=$(python3 -c 'import json,sys; print(json.loads(sys.argv[1])["position_ms"])' "$line") || return 1
   else current=$(position_ms "$line")
   fi
   checkpoint_title=$(sql "SELECT title FROM play_queue_entries WHERE queue_id=$queue AND revision=$revision AND entry_id=$entry;")
   source_title=$(title_on "$PORT")
   after=$(report)
   if [ "$before" = "$after" ] && [ -n "$checkpoint_title" ] && [ "$source_title" = "$checkpoint_title" ]; then
    if [ "$reference" = "$previous_reference" ] && [ "$current" -ge 20000 ] && [ "$previous" -ge 0 ] && [ "$current" -gt "$previous" ]; then
     position=$current
     echo "$previous_time 源前样本: $previous_line;引用=$previous_reference;实际进度=$previous"
     echo "$sampled_at 源后样本: $line;引用=$reference;实际进度=$position"
     echo "取样前后检查点=$before;曲名=$checkpoint_title"
     return
    fi
    previous=$current
    previous_reference=$reference
    previous_line=$line
    previous_time=$sampled_at
   else
    previous=-1
    previous_reference=''
   fi
  fi
  sleep 1
 done
 echo "缺少新鲜且超过容差的本机进度" >&2; return 1
}

source_audio() {
 local raw pid
 raw=$(mktemp "${EVIDENCE_DIR:-${TMPDIR:-/tmp}}/174-source-audio.XXXXXX")
 if [ "$PORT" = 8090 ]; then
  pid=$(adb -s "${ANDROID_SERIAL:?要安卓序列号}" shell pidof io.github.osmosis | tr -d '\r')
  [[ "$pid" =~ ^[0-9]+$ ]] || return 1
  adb -s "$ANDROID_SERIAL" shell dumpsys audio | python3 -c '
import json,sys
print(json.dumps({"pid":int(sys.argv[1]),"audio":sys.stdin.read()}))
' "$pid" > "$raw" || return 1
 else
  bash -c "${SOURCE_AUDIO_CMD:?桌面源要本轮 PID 绑定的 PipeWire JSON 命令}" > "$raw" || return 1
 fi
 python3 - "$raw" <<'AUDIO'
import datetime,json,re,sys
from pathlib import Path
p=Path(sys.argv[1]); sample=json.loads(p.read_text())
pid=sample["pid"]; assert isinstance(pid,int) and pid>0
if "audio" in sample:
    active=len(re.findall(r"u/pid:[0-9]+/"+str(pid)+r" state:started",sample["audio"]))
else:
    clients={o["id"] for o in sample["graph"] if o["type"].endswith(":Client")
        and str(o.get("info",{}).get("props",{}).get("application.process.id",
            o.get("info",{}).get("props",{}).get("pipewire.sec.pid")))==str(pid)}
    active=sum(o["type"].endswith(":Node") and
        o.get("info",{}).get("props",{}).get("client.id") in clients and
        o.get("info",{}).get("props",{}).get("media.class")=="Stream/Output/Audio"
        for o in sample["graph"])
sample["sampled_at"]=datetime.datetime.now(datetime.UTC).isoformat()
sample["active_outputs"]=active;p.write_text(json.dumps(sample,ensure_ascii=False)+"\n")
print(sample["sampled_at"],"源实际音频",p,"PID",pid,"输出数",active,file=sys.stderr)
print(f"{pid}|{active}")
AUDIO
}
source_stopped() {
 local sample pid count previous=0
 for _ in $(seq 1 45); do
  sample=$(source_audio) || return 1; IFS='|' read -r pid count <<< "$sample"
  if [ -z "${source_pid:-}" ]; then source_pid=$pid; fi
  [ "$pid" = "$source_pid" ] || { echo "源实例 PID 已改变" >&2; return 1; }
  if [ "$count" = 0 ]; then
   previous=$((previous+1))
   [ "$previous" -ge 2 ] && return
  else previous=0
  fi
  sleep 1
 done
 echo "源输出流未关闭" >&2; return 1
}
profile
act "$(labelled "OutputChip::touch" "输出到 本机")"
if [ "$MODE" = idle ]; then
 snapshot=$(sql "SELECT q.id || '|' || e.revision || '|' || e.entry_id FROM play_queues q
 JOIN play_queue_entries e ON e.queue_id=q.id WHERE q.account_id=$ACCOUNT_ID ORDER BY q.id DESC,e.revision DESC LIMIT 1;")
 IFS='|' read -r queue revision entry <<< "$snapshot"
 [[ "$queue" =~ ^[0-9]+$ && "$revision" =~ ^[0-9]+$ && "$entry" =~ ^[0-9]+$ ]]
else
 radio
 fresh_progress
fi
# SQL 仅造损坏现场,实际输出选择始终由 MCP 点击。
sql "INSERT INTO play_groups(account_id,version,members,outputs,queue_id,revision,entry_id,playing)
 VALUES($ACCOUNT_ID,1,ARRAY['$TARGET'],ARRAY['$TARGET'],$queue,$revision+1000000,$entry,false)
 ON CONFLICT(account_id) DO UPDATE SET version=play_groups.version+1,members=EXCLUDED.members,
 outputs=EXCLUDED.outputs,queue_id=EXCLUDED.queue_id,revision=EXCLUDED.revision,entry_id=EXCLUDED.entry_id,
 playing=false,position_us=0,anchor_wall_us=0,boundary_wall_us=NULL,alive_wall_us=NULL,play_order='{}';" >/dev/null
if [ "$MODE" != direct ]; then
 source_mark=$(wc -l < "$SOURCE_LOG")
 idle_target_mark=$(wc -l < "$TARGET_LOG")
 if [ "$MODE" = idle ]; then bash -c "$RESTART_TARGET"; fi
 bash -c "$RESTART"
 for _ in $(seq 1 60); do
  if [ "$(sql "SELECT queue_id IS NULL AND revision IS NULL AND entry_id IS NULL FROM play_groups WHERE account_id=$ACCOUNT_ID;")" = t ]; then break; fi
  sleep 1
 done
 [ "$(sql "SELECT queue_id IS NULL AND revision IS NULL AND entry_id IS NULL FROM play_groups WHERE account_id=$ACCOUNT_ID;")" = t ]
 recovered_version=$(sql "SELECT version FROM play_groups WHERE account_id=$ACCOUNT_ID;")
 for _ in $(seq 1 60); do
  state_line=$(tail -n "+$((source_mark+1))" "$SOURCE_LOG" | rg "组状态: 第 $recovered_version 版," | tail -1 || true)
  [ -n "$state_line" ] && break
  sleep 1
 done
 [ -n "$state_line" ] || { echo "恢复状态未到源客户端" >&2; exit 1; }
 echo "$(date -Iseconds) 客户端恢复状态: $state_line"
 refresh
 if [ "$MODE" = recovered ]; then radio; fresh_progress; fi
fi

# 点击前再抓当前曲目与进度,不用开始电台时的旧快照。
profile
output_handle=$(labelled "OutputChip::touch" "输出到 pc1")
if [ "$MODE" != idle ]; then
 fresh_progress
 title=$(sql "SELECT title FROM play_queue_entries WHERE queue_id=$queue AND revision=$revision AND entry_id=$entry;")
 [ -n "$title" ]
fi
if [ "$MODE" = direct ]; then
 broken=$(sql "SELECT g.revision IS NOT NULL AND NOT EXISTS(SELECT 1 FROM play_queue_entries e
 WHERE e.queue_id=g.queue_id AND e.revision=g.revision AND e.entry_id=g.entry_id) FROM play_groups g WHERE g.account_id=$ACCOUNT_ID;")
 [ "$broken" = t ] || { echo "direct 点击前已经提前恢复,此格未验" >&2; exit 1; }
 echo "$(date -Iseconds) direct 点击前仍损坏: $(sql "SELECT queue_id||'|'||revision||'|'||entry_id||'|'||version FROM play_groups WHERE account_id=$ACCOUNT_ID;")"
else
 [ "$(sql "SELECT queue_id IS NULL AND revision IS NULL AND entry_id IS NULL FROM play_groups WHERE account_id=$ACCOUNT_ID;")" = t ]
fi
if [ "$MODE" = idle ]; then
 source_stopped
 # 重启后名册异步到达,在空闲前提建立后取实际输出控件。
 for _ in $(seq 1 30); do
  output_handle=$(labelled "OutputChip::touch" "输出到 pc1")
  [ -n "$output_handle" ] && break
  sleep 1
 done
 latest=$(tail -n "+$((idle_target_mark+1))" "$TARGET_LOG" | rg "自动续播轮询" | tail -1)
 [[ "$latest" == *"放空 true"* ]] || { echo "idle 目标点击前并非空闲: $latest" >&2; exit 1; }
 echo "$(date -Iseconds) idle 目标点击前空闲: $latest"
else
 audio_sample=$(source_audio) || exit 1
 IFS='|' read -r source_pid source_outputs <<< "$audio_sample"
 [ "$source_outputs" -gt 0 ] || { echo "源起播缺实际输出流正对照" >&2; exit 1; }
fi

target_mark=$(wc -l < "$TARGET_LOG")
source_mark=$(wc -l < "$SOURCE_LOG")
server_mark=$(wc -l < "$SERVER_LOG")
started=$(date +%s)
echo "$(date -Iseconds) 点击 pc1 输出"
act "$output_handle"
if [ "$MODE" = idle ]; then
 evidence=$(mktemp -d "${EVIDENCE_DIR:-${TMPDIR:-/tmp}}/174-idle.XXXXXX")
 for _ in $(seq 1 10); do
  audio_sample=$(source_audio) || exit 1
  IFS='|' read -r pid count <<< "$audio_sample"
  [ "$pid" = "$source_pid" ] && [ "$count" = 0 ]
  sleep 1
 done
 [ "$(sql "SELECT queue_id IS NULL AND revision IS NULL AND entry_id IS NULL AND NOT playing
 FROM play_groups WHERE account_id=$ACCOUNT_ID AND outputs=ARRAY['$TARGET'] AND '$ME'=ANY(members);")" = t ]
 window="$evidence/audio-target.log"
 tail -n "+$((target_mark+1))" "$TARGET_LOG" | rg "自动续播轮询" > "$window"
 [ -s "$window" ] || { echo "idle 目标观测窗口没有新样本" >&2; exit 1; }
 if rg -q "放空 false" "$window"; then
  echo "idle 目标观测窗口发生自动起播: $window" >&2; exit 1
 fi
 echo "$(date -Iseconds) idle 目标整窗音频真相: $window ($(wc -l < "$window") 个新样本)"
 cat "$window"
 source_window="$evidence/source-poll.log"
 tail -n "+$((source_mark+1))" "$SOURCE_LOG" | rg "自动续播轮询" > "$source_window" || true
 if rg -q "放空 false" "$source_window"; then echo "idle 源观测窗口自动起播" >&2; exit 1; fi
 if [ "$PORT" = 8090 ]; then
  audio=$(adb -s "${ANDROID_SERIAL:?要安卓序列号}" shell dumpsys audio)
  pid=$(adb -s "$ANDROID_SERIAL" shell pidof io.github.osmosis | tr -d '\r')
  [ -n "$pid" ]
  if rg -q "u/pid:[0-9]+/$pid state:started" <<< "$audio"; then exit 1; fi
 fi
 echo "idle:通过;无本机播放时真实输出点击未自动播未知曲目"
 exit 0
fi
for _ in $(seq 1 30); do
 state=$(sql "SELECT queue_id || '|' || revision || '|' || entry_id || '|' || playing || '|' ||
 (position_us/1000 + CASE WHEN playing THEN GREATEST(0,(extract(epoch FROM clock_timestamp())*1000)::bigint-anchor_wall_us/1000) ELSE 0 END)
 FROM play_groups WHERE account_id=$ACCOUNT_ID AND outputs=ARRAY['$TARGET'] AND '$ME'=ANY(members);")
 IFS='|' read -r got_queue got_revision got_entry playing got_position <<< "$state"
 if [ "$got_queue|$got_revision|$got_entry|$playing" = "$queue|$revision|$entry|true" ]; then break; fi
 sleep 1
done
[ "$got_queue|$got_revision|$got_entry|$playing" = "$queue|$revision|$entry|true" ]
delta=$((got_position - position - ($(date +%s)-started)*1000))
[ "$delta" -ge -7000 ] && [ "$delta" -le 7000 ]
echo "组精确接续 queue=$queue revision=$revision entry=$entry position=$got_position delta=$delta"
if [ "$MODE" = direct ]; then
 recovery=$(tail -n "+$((server_mark+1))" "$SERVER_LOG" | rg "清除组的失效播放引用" | tail -1)
 request=$(tail -n "+$((server_mark+1))" "$SERVER_LOG" | sed 's/\x1b\[[0-9;]*m//g' | rg '/group/outputs' | rg 'status=200' | tail -1)
 [ -n "$recovery" ] && [ -n "$request" ]
 echo "本次输出操作恢复: $recovery"
 echo "本次输出响应: $request"
fi

for _ in $(seq 1 30); do
 if [ "$(title_on "$PORT")" = "$title" ] && [ "$(title_on "$TARGET_PORT")" = "$title" ]; then break; fi
 sleep 1
done
[ "$(title_on "$PORT")" = "$title" ] && [ "$(title_on "$TARGET_PORT")" = "$title" ]
target_sample() {
 local line value expected difference
 for _ in $(seq 1 30); do
  line=$(tail -n "+$((target_mark+1))" "$TARGET_LOG" | rg "自动续播轮询" | tail -1 || true)
  if [[ "$line" == *"放空 false"* ]]; then
   value=$(position_ms "$line")
   expected=$(sql "SELECT position_us/1000 + GREATEST(0,(extract(epoch FROM clock_timestamp())*1000)::bigint-anchor_wall_us/1000)
   FROM play_groups WHERE account_id=$ACCOUNT_ID AND queue_id=$queue AND revision=$revision AND entry_id=$entry AND playing;")
   [[ "$expected" =~ ^[0-9]+$ ]]
   difference=$((value-expected))
   if [ "$difference" -ge -7000 ] && [ "$difference" -le 7000 ]; then
    echo "$(date -Iseconds) pc1 实际播放器: $line;组时间线=$expected 差值=$difference" >&2
    echo "$value"; return
   fi
  fi
  sleep 1
 done
 echo "pc1 实际播放器未对上组时间线: $line" >&2; return 1
}
a=$(target_sample)
sleep 2
b=$(target_sample)
[ "$b" -gt "$a" ]
source_stopped
echo "$(date -Iseconds) 源实际输出流已关闭,本轮 PID=$source_pid"

# 遥控暂停也必须落在同一组,证明源端已是遥控器。
refresh
act "$(labelled "TransportKeys::play-key" "暂停")"
for _ in $(seq 1 10); do
 [ "$(sql "SELECT playing FROM play_groups WHERE account_id=$ACCOUNT_ID;")" = f ] && break
 sleep 1
done
[ "$(sql "SELECT playing FROM play_groups WHERE account_id=$ACCOUNT_ID;")" = f ]
echo "$MODE:通过;pc1 播放器位置推进,源端不再本机出声,遥控暂停已落库"
