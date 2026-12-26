#!/usr/bin/env bash
# 端到端:歌单视图的分组与筛选(#160)。
#
#   test/facets-e2e.sh   「我喜欢的」切「按歌手」:堆数 == 库里这个歌单的歌手去重数
#
# 驱动走应用内嵌的 MCP(桌面 8091 / 真机 8090),按元素 id 找、按无障碍动作按;
# 断言走数据库与元素树,不看截图。堆数读选中那颗分组药丸的无障碍描述
# (「12 堆」):列表是虚拟化的,滚不到的堆头不在元素树上,数行数不准。
#
# 前提:应用起着(桌面 just desktop-dev,安卓 just mcp-android)、已登录
# (test/mcp-login.sh)、just server-dev 与 osmosis-pg 在跑。
# 登录的账号默认取 .env 的 TEST_USERNAME,别的账号设 ACCOUNT。
set -euo pipefail

PORT="${PORT:-8091}"
PG_CONTAINER="${PG_CONTAINER:-osmosis-pg}"

if [ -z "${ACCOUNT:-}" ]; then
  set -a
  # shellcheck disable=SC1091
  source "$(dirname "$0")/../.env"
  set +a
  ACCOUNT="${TEST_USERNAME:?.env 里缺 TEST_USERNAME,或者设 ACCOUNT}"
fi

call() {
  curl -s -X POST "http://127.0.0.1:${PORT}/mcp" \
    -H 'Content-Type: application/json' \
    -H 'Accept: application/json, text/event-stream' \
    -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"$1\",\"arguments\":$2}}" \
  | python3 -c 'import json,sys; r=json.load(sys.stdin)["result"]["content"][0]; print(r.get("text",""))'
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

# 第 n 个匹配元素的句柄,从窗口根往下找(`if`/`for` 里长出来的也找得到)。
handle() {
  call query_element_descendants "{\"elementHandle\":$root,\"findAll\":true,\"queryStack\":[{\"matchElementId\":\"$1\"}]}" \
  | python3 -c "
import json, sys
hs = json.load(sys.stdin).get('elementHandles') or []
print(json.dumps(hs[${2:-0}]) if len(hs) > ${2:-0} else '')
"
}

must() {
  [ -n "$1" ] || { echo "找不到 $2 —— 页面不对,或者这个构建没有它" >&2; exit 1; }
}

act() {
  call invoke_accessibility_action "{\"elementHandle\":$1,\"action\":\"Default_\"}" >/dev/null
}

prop() {
  call get_element_properties "{\"elementHandle\":$1}" \
    | python3 -c "import json,sys; print(json.load(sys.stdin).get('$2') or '')"
}

sql() {
  docker exec "$PG_CONTAINER" psql -U slint -d osmosis -tAc "$1" | tr -d '[:space:]'
}

# 等某个 id 出现(want=yes)或消失(want=no),最多 30 秒。
wait_for() {
  local id=$1 want=$2
  for _ in $(seq 1 30); do
    if [ -n "$(handle "$id")" ]; then
      [ "$want" = yes ] && return 0
    else
      [ "$want" = no ] && return 0
    fi
    sleep 1
  done
  echo "失败 —— 30 秒内 $id 没有$([ "$want" = yes ] && echo 出现 || echo 消失)" >&2
  exit 1
}

# 按「歌手」分组(分组条第 2 颗:第 1 颗是「不分组」),读出分了几堆。
group_by_artist() {
  local pill
  # 分组是一颗选择型 chip,点开才摆出几种分法
  act "$(handle "FacetBar::grouping-select")"
  sleep 1
  pill=$(handle "FacetBar::grouping-pill" 1)
  must "$pill" "分组条的「歌手」"
  [ "$(prop "$pill" accessibleLabel)" = 歌手 ] \
    || { echo "分组条第 2 颗不是「歌手」,读到「$(prop "$pill" accessibleLabel)」" >&2; exit 1; }
  act "$pill"
  sleep 1
  prop "$(handle "FacetBar::grouping-select")" accessibleDescription | sed 's/ 堆$//'
}

win=$(call list_windows '{}' | python3 -c 'import json,sys; print(json.dumps(json.load(sys.stdin)["windowHandles"][0]))')
root=$(call get_window_properties "{\"windowHandle\":$win}" | python3 -c 'import json,sys; print(json.dumps(json.load(sys.stdin)["rootElementHandle"]))')

# 复位:收起播放页,去目的地 $1(全名,如「每日推荐」「我的歌单」)。
reset() {
  for _ in 1 2 3; do
    [ -n "$(call query_element_descendants "{\"elementHandle\":$root,\"findAll\":false,\"queryStack\":[{\"matchElementTypeName\":\"PlayPage\"}]}" \
      | python3 -c 'import json,sys; print("y" if json.load(sys.stdin).get("elementHandles") else "")')" ] || break
    call dispatch_key_event "{\"windowHandle\":$win,\"text\":\"\\u001b\"}" >/dev/null
    sleep 1
  done
  go_to "$1"
  sleep 2
}

reset 我的歌单
liked=$(handle "PlaylistList::touch" 0)
must "$liked" "歌单列表第一行(「我喜欢的」)"
act "$liked"
wait_for "TrackList::touch" yes
wait_for "FacetBar::grouping-select" yes
# 列表先摆缓存那份,网络那份回来会再换一次;等它稳住
sleep 5
got=$(group_by_artist)
# 界面上的规则:多歌手的歌进每一位的堆,没有歌手的归「未知歌手」一堆
want=$(sql "select count(distinct a) from local_playlist_tracks t
  join local_playlists p on p.id = t.playlist_id
  join accounts ac on ac.id = p.account_id
  join platform_tracks d on d.platform = t.platform and d.track_id = t.track_id,
  unnest(coalesce(nullif(d.artists, '{}'), array['未知歌手'])) as a
  where lower(ac.username) = lower('$ACCOUNT') and p.system = 'liked';")
[ -n "$got" ] && [ "$got" = "$want" ] \
  || { echo "失败 —— 界面分了「$got」堆,库里歌手去重是 $want" >&2; exit 1; }
echo "  「我喜欢的」按歌手:$got 堆,库里歌手去重 $want"

echo "通过"
