//! 合并决策：同步时哪些修订收下、哪些清掉、谁算冲突，都只由这里决定。
//!
//! 这个文件由 Verus 直接验证（`scripts/verify.sh`），`verus_spec` 注解就是它必须满足的规约，
//! 正常编译时全部消失。规约的含义和「任意设备、任意顺序都收敛」的证明在 `core/verify/model.rs`。
#[cfg(verus_keep_ghost)]
use crate::model::*;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// 没有清除标记时，每个条目保留的历史条数
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub const KEEP: usize = 20;
/// 时钟的两部分写成定长十六进制，超出就会破坏字符串排序
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub const MAX_WALL: u64 = 0xffff_ffff_ffff;
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub const MAX_CTR: u32 = 0xff_ffff;

/// 同一条目的一条修订。编号只在一次调用内有效
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub struct Node {
    pub id: u32,
    pub parents: Vec<u32>,
    pub purge: bool,
}

/// 对方的修订要不要收：只收版本向量还没覆盖到的
#[cfg_attr(verus_keep_ghost, verus_spec(r => ensures r == (seq > my_seen)))]
pub fn accept(seq: u64, my_seen: u64) -> bool {
    seq > my_seen
}

/// 本机已有的修订要不要留：对方见过却已不再持有，说明它已被取代
#[cfg_attr(verus_keep_ghost, verus_spec(r => ensures r == (they_hold || seq > their_seen)))]
pub fn survives(seq: u64, their_seen: u64, they_hold: bool) -> bool {
    they_hold || seq > their_seen
}

/// 是否没有后继修订。叶子多于一个就是冲突
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    requires i < nodes.len(),
    ensures r == !node_has_child(nodes@, i as int),
))]
pub fn is_leaf(nodes: &[Node], i: usize) -> bool {
    let id = nodes[i].id;
    let mut j = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            j <= nodes.len(), i < nodes.len(), id == nodes@[i as int].id,
            forall|a: int, b: int| 0 <= a < j && 0 <= b < nodes@[a].parents@.len() ==> #[trigger] nodes@[a].parents@[b] != id,
        decreases nodes.len() - j,
    ))]
    while j < nodes.len() {
        let mut k = 0;
        #[cfg_attr(verus_keep_ghost, verus_spec(
            invariant
                j < nodes.len(), i < nodes.len(), id == nodes@[i as int].id, k <= nodes@[j as int].parents@.len(),
                forall|a: int, b: int| 0 <= a < j && 0 <= b < nodes@[a].parents@.len() ==> #[trigger] nodes@[a].parents@[b] != id,
                forall|b: int| 0 <= b < k ==> #[trigger] nodes@[j as int].parents@[b] != id,
            decreases nodes@[j as int].parents@.len() - k,
        ))]
        while k < nodes[j].parents.len() {
            if nodes[j].parents[k] == id {
                return false;
            }
            k += 1;
        }
        j += 1;
    }
    true
}

/// 清理一个条目的修订，返回每条是否保留。`nodes` 必须按时间戳从新到旧排好。
/// 有彻底删除标记：比最新标记旧的全部清掉。否则留最近 KEEP 条，叶子永远保留。
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r@.len() == nodes@.len(),
        forall|i: int| 0 <= i < nodes@.len() ==> #[trigger] r@[i] == node_kept(nodes@, i),
))]
pub fn plan(nodes: &[Node]) -> Vec<bool> {
    let mut cut = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            cut <= nodes.len(),
            forall|a: int| 0 <= a < cut ==> !(#[trigger] nodes@[a]).purge,
        decreases nodes.len() - cut,
    ))]
    while cut < nodes.len() && !nodes[cut].purge {
        cut += 1;
    }
    let mut out: Vec<bool> = Vec::new();
    let mut i = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            i <= nodes.len(), cut <= nodes.len(), out@.len() == i,
            forall|a: int| 0 <= a < cut ==> !(#[trigger] nodes@[a]).purge,
            cut < nodes.len() ==> nodes@[cut as int].purge,
            forall|a: int| 0 <= a < i ==> #[trigger] out@[a] == node_kept(nodes@, a),
        decreases nodes.len() - i,
    ))]
    while i < nodes.len() {
        let keep = if cut < nodes.len() { i <= cut } else { i < KEEP || is_leaf(nodes, i) };
        #[cfg(verus_keep_ghost)]
        proof! {
            if cut < nodes.len() {
                assert(nodes@[cut as int].purge);
                if i > cut { assert(node_purged(nodes@, i as int)); }
            }
        }
        out.push(keep);
        i += 1;
    }
    out
}

/// 下一个时钟值：严格晚于本机用过的和见过的一切。到达上限时返回 None，绝不倒退
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    requires last.1 <= MAX_CTR, seen.1 <= MAX_CTR,
    ensures
        match r {
            Some(n) => clock_value(n) > clock_value(last) && clock_value(n) > clock_value(seen) && n.0 <= MAX_WALL && n.1 <= MAX_CTR,
            None => last.0 >= MAX_WALL || seen.0 >= MAX_WALL || now > MAX_WALL,
        },
))]
pub fn next_clock(last: (u64, u32), seen: (u64, u32), now: u64) -> Option<(u64, u32)> {
    let top = if seen.0 > last.0 || (seen.0 == last.0 && seen.1 > last.1) { seen } else { last };
    let n = if now > top.0 {
        (now, 0)
    } else if top.1 < MAX_CTR {
        (top.0, top.1 + 1)
    } else if top.0 < MAX_WALL {
        (top.0 + 1, 0)
    } else {
        return None;
    };
    if n.0 <= MAX_WALL { Some(n) } else { None }
}
