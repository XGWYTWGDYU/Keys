//! 同步合并的模型与证明。
//!
//! 世界 = 所有设备写过的修订（log）+ 每台设备的状态 + 所有发出过的快照（含备份文件）。
//! 每一步是：某台设备写入一条修订、发出快照、或收下任意一份旧快照。快照可以丢、可以乱序、可以重复。
use crate::merge::*;
use vstd::prelude::*;

verus! {

// ---------------------------------------------------------------- merge.rs 的规约

pub open spec fn node_has_child(n: Seq<Node>, i: int) -> bool {
    exists|j: int, k: int| 0 <= j < n.len() && 0 <= k < n[j].parents@.len() && #[trigger] n[j].parents@[k] == n[i].id
}
pub open spec fn node_purged(n: Seq<Node>, i: int) -> bool {
    exists|j: int| 0 <= j < i && (#[trigger] n[j]).purge
}
pub open spec fn node_kept(n: Seq<Node>, i: int) -> bool {
    if exists|j: int| 0 <= j < n.len() && (#[trigger] n[j]).purge { !node_purged(n, i) } else { i < KEEP || !node_has_child(n, i) }
}
pub open spec fn clock_value(c: (u64, u32)) -> int { c.0 * 0x100_0000 + c.1 }

// ---------------------------------------------------------------- 模型

/// 一条修订由「哪台设备的第几条」唯一确定
pub struct Dot { pub dev: int, pub seq: nat }
pub struct Info { pub item: int, pub t: int, pub purge: bool, pub parents: Set<Dot> }
pub type Log = Map<Dot, Info>;
/// seen：版本向量；held：现存的修订；clock：用过或见过的最大时钟
pub struct State { pub seen: spec_fn(int) -> nat, pub held: Set<Dot>, pub clock: int }

/// 时间戳全序：先比时钟，再比设备号
pub open spec fn lt(l: Log, a: Dot, b: Dot) -> bool { l[a].t < l[b].t || (l[a].t == l[b].t && a.dev < b.dev) }
pub open spec fn cov(s: State, d: Dot) -> bool { 1 <= d.seq <= (s.seen)(d.dev) }
/// b 与 a 同条目且更新
pub open spec fn above(l: Log, a: Dot, b: Dot) -> bool { l[a].item == l[b].item && lt(l, a, b) }

pub open spec fn has_child(l: Log, s: Set<Dot>, r: Dot) -> bool { exists|c: Dot| #[trigger] s.contains(c) && l[c].parents.contains(r) }
pub open spec fn dominated(l: Log, s: Set<Dot>, r: Dot) -> bool { exists|q: Dot| #[trigger] s.contains(q) && l[q].purge && above(l, r, q) }
pub open spec fn has_purge(l: Log, s: Set<Dot>, item: int) -> bool { exists|q: Dot| #[trigger] s.contains(q) && l[q].purge && l[q].item == item }
pub open spec fn newer(l: Log, s: Set<Dot>, r: Dot) -> Set<Dot> { s.filter(|x: Dot| above(l, r, x)) }
/// 清理规则（与 merge::plan 等价，见 plan_matches_model）
pub open spec fn kept(l: Log, s: Set<Dot>, r: Dot) -> bool {
    if has_purge(l, s, l[r].item) { !dominated(l, s, r) } else { newer(l, s, r).len() < KEEP || !has_child(l, s, r) }
}
pub open spec fn compact(l: Log, s: Set<Dot>) -> Set<Dot> { s.filter(|r: Dot| kept(l, s, r)) }

pub open spec fn max(a: nat, b: nat) -> nat { if a >= b { a } else { b } }
/// 合并（清理之前）
pub open spec fn raw_held(a: State, m: State) -> Set<Dot> {
    a.held.filter(|r: Dot| m.held.contains(r) || !cov(m, r)).union(m.held.filter(|r: Dot| !cov(a, r)))
}
pub open spec fn merged(l: Log, a: State, m: State, clock: int) -> State {
    State { seen: |d: int| max((a.seen)(d), (m.seen)(d)), held: compact(l, raw_held(a, m)), clock }
}
pub open spec fn appended(l: Log, a: State, n: Dot, t: int) -> State {
    State { seen: |d: int| if d == n.dev { n.seq } else { (a.seen)(d) }, held: compact(l, a.held.insert(n)), clock: t }
}

pub struct World { pub log: Log, pub st: spec_fn(int) -> State, pub sent: spec_fn(State) -> bool }

pub open spec fn init(w: World) -> bool {
    &&& w.log.dom() =~= Set::empty()
    &&& forall|d: int| (#[trigger] (w.st)(d)).held =~= Set::empty() && forall|e: int| #[trigger] ((w.st)(d).seen)(e) == 0
    &&& forall|m: State| !#[trigger] (w.sent)(m)
}
pub open spec fn others_same(w: World, v: World, d: int) -> bool { forall|e: int| e != d ==> #[trigger] (v.st)(e) == (w.st)(e) }

/// 设备 d 写入一条修订；父修订是它手里的任意一部分（写入者实际看过的那些）
pub open spec fn write(w: World, v: World, d: int, i: Info) -> bool {
    let a = (w.st)(d);
    let n = Dot { dev: d, seq: (a.seen)(d) + 1 };
    &&& i.t > a.clock
    &&& forall|p: Dot| #[trigger] i.parents.contains(p) ==> a.held.contains(p) && w.log[p].item == i.item
    &&& v.log == w.log.insert(n, i)
    &&& (v.st)(d) == appended(v.log, a, n, i.t)
    &&& others_same(w, v, d) && v.sent == w.sent
}
pub open spec fn send(w: World, v: World, d: int) -> bool {
    v.log == w.log && v.st == w.st && forall|m: State| #[trigger] (v.sent)(m) ==> (w.sent)(m) || m == (w.st)(d)
}
/// 设备 d 收下任意一份曾经发出的快照；时钟追上收到的每一条
pub open spec fn receive(w: World, v: World, d: int, m: State) -> bool {
    let a = (w.st)(d);
    let c = (v.st)(d).clock;
    &&& (w.sent)(m)
    &&& c >= a.clock && forall|r: Dot| #[trigger] m.held.contains(r) && !cov(a, r) ==> w.log[r].t <= c
    &&& (v.st)(d) == merged(w.log, a, m, c)
    &&& v.log == w.log && others_same(w, v, d) && v.sent == w.sent
}
pub open spec fn next(w: World, v: World) -> bool {
    ||| exists|d: int, i: Info| write(w, v, d, i)
    ||| exists|d: int| send(w, v, d)
    ||| exists|d: int, m: State| receive(w, v, d, m)
}

// ---------------------------------------------------------------- 不变式

pub open spec fn log_ok(l: Log) -> bool {
    &&& forall|a: Dot, p: Dot| #[trigger] l.dom().contains(a) && #[trigger] l[a].parents.contains(p) ==> l.dom().contains(p) && above(l, p, a)
    &&& forall|a: Dot, b: Dot| #[trigger] l.dom().contains(a) && #[trigger] l.dom().contains(b) && a.dev == b.dev && a.seq < b.seq ==> l[a].t < l[b].t
}
/// 清理前后都成立的部分
pub open spec fn base_ok(l: Log, s: State) -> bool {
    &&& forall|r: Dot| #[trigger] s.held.contains(r) ==> cov(s, r) && l[r].t <= s.clock
    &&& forall|r: Dot| #[trigger] cov(s, r) ==> l.dom().contains(r)
    &&& forall|c: Dot, p: Dot| #[trigger] cov(s, c) && #[trigger] l[c].parents.contains(p) ==> cov(s, p)
    // 被清掉的修订，它的祖先也都已清掉
    &&& forall|c: Dot, p: Dot| #[trigger] cov(s, c) && !s.held.contains(c) && #[trigger] l[c].parents.contains(p) ==> !s.held.contains(p)
    // 只有被取代的才会被清掉
    &&& forall|r: Dot| #[trigger] cov(s, r) && !s.held.contains(r) ==> gone_ok(l, s, r)
    &&& forall|r: Dot| #[trigger] cov(s, r) && !s.held.contains(r) ==> exists|h: Dot| #[trigger] s.held.contains(h) && above(l, r, h)
}
pub open spec fn purged(l: Log, s: State, r: Dot) -> bool { exists|q: Dot| #[trigger] cov(s, q) && l[q].purge && above(l, r, q) }
pub open spec fn succeeded(l: Log, s: State, r: Dot) -> bool { exists|c: Dot| #[trigger] cov(s, c) && l[c].parents.contains(r) }
pub open spec fn gone_ok(l: Log, s: State, r: Dot) -> bool { purged(l, s, r) || (!l[r].purge && succeeded(l, s, r)) }

pub open spec fn ok(l: Log, s: State) -> bool {
    &&& base_ok(l, s)
    &&& forall|r: Dot| #[trigger] s.held.contains(r) ==> !purged(l, s, r)
    &&& compact(l, s.held) =~= s.held
}
pub open spec fn world_ok(w: World) -> bool {
    &&& log_ok(w.log)
    &&& forall|d: int| ok(w.log, #[trigger] (w.st)(d))
    &&& forall|m: State| #[trigger] (w.sent)(m) ==> ok(w.log, m)
    // 每台设备最清楚自己写到第几条、用到什么时钟
    &&& forall|r: Dot| #[trigger] w.log.dom().contains(r) ==> cov((w.st)(r.dev), r) && w.log[r].t <= (w.st)(r.dev).clock
}

// ---------------------------------------------------------------- 引理

/// 非空集合里必有时间戳最大的
proof fn top_of(l: Log, s: Set<Dot>) -> (m: Dot)
    requires log_ok(l), s.len() > 0, forall|r: Dot| #[trigger] s.contains(r) ==> l.dom().contains(r),
    ensures s.contains(m), forall|r: Dot| #[trigger] s.contains(r) ==> r == m || lt(l, r, m),
    decreases s.len(),
{
    let x = s.choose();
    assert(s.contains(x));
    let rest = s.remove(x);
    if rest.len() == 0 {
        assert forall|r: Dot| #[trigger] s.contains(r) implies r == x || lt(l, r, x) by { if r != x { assert(rest.contains(r)); } }
        x
    } else {
        let y = top_of(l, rest);
        let m = if lt(l, x, y) { y } else { x };
        assert forall|r: Dot| #[trigger] s.contains(r) implies r == m || lt(l, r, m) by {
            if r != x { assert(rest.contains(r)); }
            assert(l.dom().contains(x) && l.dom().contains(y));
        }
        m
    }
}

/// 某条目里，满足条件的修订中最新的一条
proof fn top_where(l: Log, s: Set<Dot>, r: Dot, only_purge: bool) -> (m: Dot)
    requires log_ok(l), s.contains(r), only_purge ==> l[r].purge, forall|x: Dot| #[trigger] s.contains(x) ==> l.dom().contains(x),
    ensures
        s.contains(m), l[m].item == l[r].item, only_purge ==> l[m].purge, m == r || lt(l, r, m),
        forall|x: Dot| #[trigger] s.contains(x) && l[x].item == l[r].item && (only_purge ==> l[x].purge) ==> x == m || lt(l, x, m),
{
    let f = s.filter(|x: Dot| l[x].item == l[r].item && (only_purge ==> l[x].purge));
    assert(f.contains(r));
    let m = top_of(l, f);
    assert forall|x: Dot| #[trigger] s.contains(x) && l[x].item == l[r].item && (only_purge ==> l[x].purge) implies x == m || lt(l, x, m) by { assert(f.contains(x)); }
    m
}

pub open spec fn all_seen(l: Log, s: State) -> Set<Dot> { l.dom().filter(|r: Dot| cov(s, r)) }

/// 见过的里面最新的一条，一定还在手里
proof fn top_is_held(l: Log, s: State, r: Dot) -> (m: Dot)
    requires log_ok(l), base_ok(l, s), cov(s, r),
    ensures s.held.contains(m), l[m].item == l[r].item, m == r || lt(l, r, m), forall|x: Dot| #[trigger] cov(s, x) && l[x].item == l[r].item ==> x == m || lt(l, x, m),
{
    let all = all_seen(l, s);
    assert(all.contains(r));
    let m = top_where(l, all, r, false);
    assert(cov(s, m));
    if !s.held.contains(m) {
        let h = choose|h: Dot| #[trigger] s.held.contains(h) && above(l, m, h);
        assert(cov(s, h));
        assert(all.contains(h));
    }
    assert forall|x: Dot| #[trigger] cov(s, x) && l[x].item == l[r].item implies x == m || lt(l, x, m) by { assert(all.contains(x)); }
    m
}

proof fn newer_monotone(l: Log, s: Set<Dot>, t: Set<Dot>, a: Dot, b: Dot)
    requires t.subset_of(s), a == b || above(l, a, b),
    ensures newer(l, t, b).len() <= newer(l, s, a).len(),
{
    assert(newer(l, t, b).subset_of(newer(l, s, a)));
    vstd::set_lib::lemma_len_subset(newer(l, t, b), newer(l, s, a));
}

/// 清理保持基本不变式
proof fn compact_base(l: Log, s: State)
    requires log_ok(l), base_ok(l, s),
    ensures base_ok(l, State { held: compact(l, s.held), ..s }),
{
    let h = s.held;
    let k = compact(l, h);
    let z = State { held: k, ..s };
    assert(forall|r: Dot| cov(z, r) == cov(s, r));
    assert(k.subset_of(h));
    // 祖先一起清掉
    assert forall|c: Dot, p: Dot| #[trigger] cov(z, c) && !k.contains(c) && #[trigger] l[c].parents.contains(p) implies !k.contains(p) by {
        assert(cov(s, c));
        assert(l.dom().contains(c));
        assert(above(l, p, c));
        if h.contains(c) && h.contains(p) {
            if has_purge(l, h, l[c].item) {
                let q = choose|q: Dot| #[trigger] h.contains(q) && l[q].purge && above(l, c, q);
                assert(above(l, p, q));
                assert(dominated(l, h, p));
            } else {
                newer_monotone(l, h, h, p, c);
                assert(has_child(l, h, p));
            }
        }
    }
    assert forall|r: Dot| #[trigger] cov(z, r) && !k.contains(r) implies gone_ok(l, z, r) by {
        assert(cov(s, r));
        if !h.contains(r) {
            assert(gone_ok(l, s, r));
            if purged(l, s, r) { let q = choose|q: Dot| #[trigger] cov(s, q) && l[q].purge && above(l, r, q); assert(cov(z, q)); }
            else { let c = choose|c: Dot| #[trigger] cov(s, c) && l[c].parents.contains(r); assert(cov(z, c)); }
        } else if has_purge(l, h, l[r].item) {
            let q = choose|q: Dot| #[trigger] h.contains(q) && l[q].purge && above(l, r, q);
            assert(cov(z, q));
        } else {
            let c = choose|c: Dot| #[trigger] h.contains(c) && l[c].parents.contains(r);
            assert(cov(z, c));
            assert(!l[r].purge);
        }
    }
    // 最新的一条永远留下
    assert forall|r: Dot| #[trigger] cov(z, r) && !k.contains(r) implies exists|x: Dot| #[trigger] k.contains(x) && above(l, r, x) by {
        assert(cov(s, r));
        let m = top_is_held(l, s, r);
        assert(newer(l, h, m) =~= Set::empty()) by {
            assert forall|x: Dot| !newer(l, h, m).contains(x) by { if h.contains(x) && above(l, m, x) { assert(cov(s, x)); } }
        }
        assert(!dominated(l, h, m)) by {
            if dominated(l, h, m) { let q = choose|q: Dot| #[trigger] h.contains(q) && l[q].purge && above(l, m, q); assert(newer(l, h, m).contains(q)); }
        }
        assert(k.contains(m));
    }
}

/// 清理之后：比已知删除标记旧的都不在了
proof fn compact_purges(l: Log, s: State)
    requires log_ok(l), base_ok(l, s),
    ensures ({ let z = State { held: compact(l, s.held), ..s }; forall|r: Dot| #[trigger] z.held.contains(r) ==> !purged(l, z, r) }),
{
    let h = s.held;
    let k = compact(l, h);
    let z = State { held: k, ..s };
    assert forall|r: Dot| #[trigger] k.contains(r) implies !purged(l, z, r) by {
        if purged(l, z, r) {
            let q = choose|q: Dot| #[trigger] cov(z, q) && l[q].purge && above(l, r, q);
            let all = all_seen(l, s);
            assert(cov(s, q));
            assert(all.contains(q));
            let t = top_where(l, all, q, true);
            assert(cov(s, t));
            if !h.contains(t) {
                assert(gone_ok(l, s, t));
                let u = choose|u: Dot| #[trigger] cov(s, u) && l[u].purge && above(l, t, u);
                assert(all.contains(u));
            }
            assert(above(l, r, t));
            assert(dominated(l, h, r));
            assert(has_purge(l, h, l[r].item));
        }
    }
}

/// 清理保持全部不变式，并且清理两次等于一次
proof fn compact_ok(l: Log, s: State)
    requires log_ok(l), base_ok(l, s),
    ensures ok(l, State { held: compact(l, s.held), ..s }),
{
    let h = s.held;
    let k = compact(l, h);
    let z = State { held: k, ..s };
    compact_base(l, s);
    compact_purges(l, s);
    assert forall|r: Dot| k.contains(r) implies #[trigger] kept(l, k, r) by {
        assert(cov(s, r));
        assert(!purged(l, z, r));
        if dominated(l, k, r) { let q = choose|q: Dot| #[trigger] k.contains(q) && l[q].purge && above(l, r, q); assert(cov(z, q)); }
        if !has_purge(l, k, l[r].item) {
            if has_purge(l, h, l[r].item) {
                let q = choose|q: Dot| #[trigger] h.contains(q) && l[q].purge && l[q].item == l[r].item;
                assert(cov(s, q));
                assert forall|x: Dot| #[trigger] h.contains(x) implies l.dom().contains(x) by { assert(cov(s, x)); }
                let t = top_where(l, h, q, true);
                assert(!dominated(l, h, t));
                assert(k.contains(t));
            }
            newer_monotone(l, h, k, r, r);
            if has_child(l, k, r) { let c = choose|c: Dot| #[trigger] k.contains(c) && l[c].parents.contains(r); assert(h.contains(c)); }
        }
    }
    assert(compact(l, k) =~= k);
}

/// 合并两个合法状态，结果仍合法
proof fn merge_ok(l: Log, a: State, m: State, clock: int)
    requires
        log_ok(l), ok(l, a), ok(l, m), clock >= a.clock,
        forall|r: Dot| #[trigger] m.held.contains(r) && !cov(a, r) ==> l[r].t <= clock,
    ensures ok(l, merged(l, a, m, clock)),
{
    let z = State { seen: |d: int| max((a.seen)(d), (m.seen)(d)), held: raw_held(a, m), clock };
    let h = z.held;
    assert(forall|r: Dot| #[trigger] cov(z, r) <==> cov(a, r) || cov(m, r));
    assert forall|r: Dot| #[trigger] h.contains(r) implies cov(z, r) && l[r].t <= z.clock by { if a.held.contains(r) { assert(cov(a, r)); } else { assert(cov(m, r)); } }
    assert forall|c: Dot, p: Dot| #[trigger] cov(z, c) && #[trigger] l[c].parents.contains(p) implies cov(z, p) by { if cov(a, c) { assert(cov(a, p)); } else { assert(cov(m, p)); } }
    // 不在结果里的，必定是其中一方清掉的
    assert forall|r: Dot| #[trigger] cov(z, r) && !h.contains(r) implies (cov(a, r) && !a.held.contains(r)) || (cov(m, r) && !m.held.contains(r)) by {}
    assert forall|c: Dot, p: Dot| #[trigger] cov(z, c) && !h.contains(c) && #[trigger] l[c].parents.contains(p) implies !h.contains(p) by {
        if cov(a, c) && !a.held.contains(c) { assert(cov(a, p) && !a.held.contains(p)); } else { assert(cov(m, p) && !m.held.contains(p)); }
    }
    assert forall|r: Dot| #[trigger] cov(z, r) && !h.contains(r) implies gone_ok(l, z, r) by {
        let s = if cov(a, r) && !a.held.contains(r) { a } else { m };
        assert(gone_ok(l, s, r));
        if purged(l, s, r) { let q = choose|q: Dot| #[trigger] cov(s, q) && l[q].purge && above(l, r, q); assert(cov(z, q)); }
        else { let c = choose|c: Dot| #[trigger] cov(s, c) && l[c].parents.contains(r); assert(cov(z, c)); }
    }
    assert forall|r: Dot| #[trigger] cov(z, r) && !h.contains(r) implies exists|x: Dot| #[trigger] h.contains(x) && above(l, r, x) by {
        let all = all_seen(l, z);
        assert(l.dom().contains(r)) by { if cov(a, r) {} else { assert(cov(m, r)); } }
        assert(all.contains(r));
        let t = top_where(l, all, r, false);
        assert(cov(z, t));
        if cov(a, t) && !a.held.contains(t) { let x = choose|x: Dot| #[trigger] a.held.contains(x) && above(l, t, x); assert(cov(a, x)); assert(cov(z, x)); assert(all.contains(x)); }
        if cov(m, t) && !m.held.contains(t) { let x = choose|x: Dot| #[trigger] m.held.contains(x) && above(l, t, x); assert(cov(m, x)); assert(cov(z, x)); assert(all.contains(x)); }
        assert(h.contains(t));
    }
    assert(base_ok(l, z));
    compact_ok(l, z);
    assert(merged(l, a, m, clock) == State { held: compact(l, z.held), ..z });
}

/// 别处新写了一条，不影响还没见过它的状态
proof fn log_grows(l: Log, n: Dot, i: Info, s: State)
    requires ok(l, s), log_ok(l), !l.dom().contains(n), !cov(s, n),
    ensures ok(l.insert(n, i), s),
{
    let k = l.insert(n, i);
    assert(forall|r: Dot| #[trigger] cov(s, r) ==> r != n && k[r] == l[r]);
    assert(forall|r: Dot| #[trigger] s.held.contains(r) ==> cov(s, r));
    assert forall|r: Dot| #[trigger] cov(s, r) && !s.held.contains(r) implies gone_ok(k, s, r) by {
        assert(gone_ok(l, s, r));
        if purged(l, s, r) { let q = choose|q: Dot| #[trigger] cov(s, q) && l[q].purge && above(l, r, q); assert(above(k, r, q)); assert(purged(k, s, r)); }
        else { let c = choose|c: Dot| #[trigger] cov(s, c) && l[c].parents.contains(r); assert(k[c].parents.contains(r)); assert(succeeded(k, s, r)); }
    }
    assert forall|r: Dot| #[trigger] cov(s, r) && !s.held.contains(r) implies exists|h: Dot| #[trigger] s.held.contains(h) && above(k, r, h) by {
        let h = choose|h: Dot| #[trigger] s.held.contains(h) && above(l, r, h);
        assert(s.held.contains(h) && above(k, r, h));
    }
    assert forall|r: Dot| #[trigger] s.held.contains(r) implies !purged(k, s, r) by {
        if purged(k, s, r) { let q = choose|q: Dot| #[trigger] cov(s, q) && k[q].purge && above(k, r, q); assert(above(l, r, q)); assert(purged(l, s, r)); }
    }
    assert forall|r: Dot| s.held.contains(r) implies kept(k, s.held, r) by {
        assert(compact(l, s.held).contains(r));
        assert(newer(k, s.held, r) =~= newer(l, s.held, r));
        let h = s.held;
        assert(has_child(k, h, r) == has_child(l, h, r)) by {
            if has_child(k, h, r) { let c = choose|c: Dot| #[trigger] h.contains(c) && k[c].parents.contains(r); assert(l[c].parents.contains(r)); }
            if has_child(l, h, r) { let c = choose|c: Dot| #[trigger] h.contains(c) && l[c].parents.contains(r); assert(k[c].parents.contains(r)); }
        }
        if dominated(k, h, r) { let q = choose|q: Dot| #[trigger] h.contains(q) && k[q].purge && above(k, r, q); assert(cov(s, q)); assert(purged(k, s, r)); }
        if has_purge(l, h, l[r].item) { let q = choose|q: Dot| #[trigger] h.contains(q) && l[q].purge && l[q].item == l[r].item; assert(k[q].purge && k[q].item == k[r].item); assert(has_purge(k, h, k[r].item)); }
    }
    assert(compact(k, s.held) =~= s.held);
}

proof fn write_ok(w: World, v: World, d: int, i: Info)
    requires world_ok(w), write(w, v, d, i),
    ensures world_ok(v),
{
    let (l, k, a) = (w.log, v.log, (w.st)(d));
    let n = Dot { dev: d, seq: (a.seen)(d) + 1 };
    assert(ok(l, a));
    assert(!cov(a, n));
    assert(!l.dom().contains(n));
    assert(k.dom() =~= l.dom().insert(n));
    // 没有任何状态见过 n
    assert forall|s: State| ok(l, s) implies !cov(s, n) by { if cov(s, n) { assert(l.dom().contains(n)); } }
    assert forall|x: Dot, p: Dot| #[trigger] k.dom().contains(x) && #[trigger] k[x].parents.contains(p) implies k.dom().contains(p) && above(k, p, x) by {
        if x == n { assert(a.held.contains(p)); assert(cov(a, p)); } else { assert(l.dom().contains(x) && l[x].parents.contains(p)); assert(above(l, p, x)); }
    }
    assert forall|x: Dot, y: Dot| #[trigger] k.dom().contains(x) && #[trigger] k.dom().contains(y) && x.dev == y.dev && x.seq < y.seq implies k[x].t < k[y].t by {
        if x == n { assert(l.dom().contains(y)); assert(cov(a, y)); }
        else if y == n { assert(l.dom().contains(x)); assert(l[x].t <= a.clock); }
        else { assert(l.dom().contains(x) && l.dom().contains(y)); }
    }
    assert(log_ok(k));
    log_grows(l, n, i, a);
    let z = State { seen: |e: int| if e == n.dev { n.seq } else { (a.seen)(e) }, held: a.held.insert(n), clock: i.t };
    assert(forall|r: Dot| #[trigger] cov(z, r) <==> cov(a, r) || r == n);
    assert(base_ok(k, z)) by {
        assert forall|r: Dot| #[trigger] cov(z, r) && !z.held.contains(r) implies gone_ok(k, z, r) by {
            assert(cov(a, r) && gone_ok(k, a, r));
            if purged(k, a, r) { let q = choose|q: Dot| #[trigger] cov(a, q) && k[q].purge && above(k, r, q); assert(cov(z, q)); }
            else { let c = choose|c: Dot| #[trigger] cov(a, c) && k[c].parents.contains(r); assert(cov(z, c)); }
        }
        assert forall|r: Dot| #[trigger] cov(z, r) && !z.held.contains(r) implies exists|h: Dot| #[trigger] z.held.contains(h) && above(k, r, h) by {
            assert(cov(a, r));
            let h = choose|h: Dot| #[trigger] a.held.contains(h) && above(k, r, h);
            assert(z.held.contains(h));
        }
        assert forall|c: Dot, p: Dot| #[trigger] cov(z, c) && #[trigger] k[c].parents.contains(p) implies cov(z, p) by {
            if c == n { assert(a.held.contains(p)); } else { assert(cov(a, c)); assert(cov(a, p)); }
        }
        assert forall|c: Dot, p: Dot| #[trigger] cov(z, c) && !z.held.contains(c) && #[trigger] k[c].parents.contains(p) implies !z.held.contains(p) by {
            assert(cov(a, c)); assert(cov(a, p)); assert(!a.held.contains(p));
        }
        assert forall|r: Dot| #[trigger] z.held.contains(r) implies cov(z, r) && k[r].t <= z.clock by { if r != n { assert(a.held.contains(r)); assert(cov(a, r)); } }
    }
    compact_ok(k, z);
    assert((v.st)(d) == State { held: compact(k, z.held), ..z });
    assert forall|e: int| ok(k, #[trigger] (v.st)(e)) by { if e != d { assert(ok(l, (w.st)(e))); log_grows(l, n, i, (w.st)(e)); } }
    assert forall|m: State| #[trigger] (v.sent)(m) implies ok(k, m) by { assert(ok(l, m)); log_grows(l, n, i, m); }
    assert forall|r: Dot| #[trigger] k.dom().contains(r) implies cov((v.st)(r.dev), r) && k[r].t <= (v.st)(r.dev).clock by {
        if r != n { assert(l.dom().contains(r)); }
    }
}

proof fn receive_ok(w: World, v: World, d: int, m: State)
    requires world_ok(w), receive(w, v, d, m),
    ensures world_ok(v),
{
    let a = (w.st)(d);
    assert(ok(w.log, a) && ok(w.log, m));
    merge_ok(w.log, a, m, (v.st)(d).clock);
    assert forall|e: int| ok(v.log, #[trigger] (v.st)(e)) by { if e != d { assert(ok(w.log, (w.st)(e))); } }
    assert forall|r: Dot| #[trigger] v.log.dom().contains(r) implies cov((v.st)(r.dev), r) && v.log[r].t <= (v.st)(r.dev).clock by { assert(cov((w.st)(r.dev), r)); }
}

// ---------------------------------------------------------------- 定理

pub open spec fn run(t: Seq<World>) -> bool { t.len() > 0 && init(t[0]) && forall|i: int| 0 <= i < t.len() - 1 ==> next(#[trigger] t[i], t[i + 1]) }

/// 定理 1：从空白开始，任意多台设备、任意多步之后，不变式都成立
pub proof fn always_ok(t: Seq<World>, i: int)
    requires run(t), 0 <= i < t.len(),
    ensures world_ok(t[i]),
    decreases i,
{
    if i == 0 {
        let w = t[0];
        assert forall|d: int| ok(w.log, #[trigger] (w.st)(d)) by {
            let s = (w.st)(d);
            assert forall|r: Dot| !#[trigger] cov(s, r) by { assert((s.seen)(r.dev) == 0); }
            assert(compact(w.log, s.held) =~= s.held);
        }
    } else {
        always_ok(t, i - 1);
        let (w, v) = (t[i - 1], t[i]);
        assert(next(t[i - 1], t[i - 1 + 1]));
        if exists|d: int, x: Info| write(w, v, d, x) {
            let (d, x) = choose|d: int, x: Info| write(w, v, d, x);
            write_ok(w, v, d, x);
        } else if exists|d: int, m: State| receive(w, v, d, m) {
            let (d, m) = choose|d: int, m: State| receive(w, v, d, m);
            receive_ok(w, v, d, m);
        } else {
            let d = choose|d: int| send(w, v, d);
            assert(ok(w.log, (w.st)(d)));
        }
    }
}

/// 界面显示的当前内容
pub open spec fn current(l: Log, s: State, r: Dot) -> bool { s.held.contains(r) && forall|x: Dot| #[trigger] s.held.contains(x) ==> !above(l, r, x) }
/// 叶子：多于一个就提示冲突
pub open spec fn leaf(l: Log, s: State, r: Dot) -> bool { s.held.contains(r) && !has_child(l, s.held, r) }
pub open spec fn same_seen(a: State, b: State) -> bool { forall|d: int| #[trigger] (a.seen)(d) == (b.seen)(d) }

/// 定理 2：叶子只取决于见过什么——没有后继、也没被彻底删除的修订一定都在。
/// 因此不会漏报冲突（并发修改不丢），也不会误报
pub proof fn leaf_exact(l: Log, s: State, r: Dot)
    requires log_ok(l), ok(l, s),
    ensures leaf(l, s, r) <==> cov(s, r) && !succeeded(l, s, r) && !purged(l, s, r),
{
    if leaf(l, s, r) {
        assert(cov(s, r));
        if succeeded(l, s, r) { let c = choose|c: Dot| #[trigger] cov(s, c) && l[c].parents.contains(r); if s.held.contains(c) { assert(has_child(l, s.held, r)); } }
    }
    if cov(s, r) && !succeeded(l, s, r) && !purged(l, s, r) {
        if !s.held.contains(r) { assert(gone_ok(l, s, r)); }
        if has_child(l, s.held, r) { let c = choose|c: Dot| #[trigger] s.held.contains(c) && l[c].parents.contains(r); assert(cov(s, c)); }
    }
}

/// 定理 3：当前内容就是见过的里面最新的一条
pub proof fn current_exact(l: Log, s: State, r: Dot)
    requires log_ok(l), ok(l, s),
    ensures current(l, s, r) <==> cov(s, r) && forall|x: Dot| #[trigger] cov(s, x) ==> !above(l, r, x),
{
    if current(l, s, r) {
        assert(cov(s, r));
        let m = top_is_held(l, s, r);
        assert forall|x: Dot| #[trigger] cov(s, x) implies !above(l, r, x) by { assert(!above(l, r, m)); }
    }
    if cov(s, r) && forall|x: Dot| #[trigger] cov(s, x) ==> !above(l, r, x) {
        let m = top_is_held(l, s, r);
        assert(cov(s, m));
        assert(m == r);
        assert forall|x: Dot| #[trigger] s.held.contains(x) implies !above(l, r, x) by { assert(cov(s, x)); }
    }
}

/// 定理 4（收敛）：见过同样修订的两台设备，不论各自经历了什么顺序，当前内容和冲突都相同
pub proof fn converge(t: Seq<World>, i: int, d: int, e: int, r: Dot)
    requires run(t), 0 <= i < t.len(), same_seen((t[i].st)(d), (t[i].st)(e)),
    ensures
        current(t[i].log, (t[i].st)(d), r) == current(t[i].log, (t[i].st)(e), r),
        leaf(t[i].log, (t[i].st)(d), r) == leaf(t[i].log, (t[i].st)(e), r),
{
    always_ok(t, i);
    let (l, a, b) = (t[i].log, (t[i].st)(d), (t[i].st)(e));
    assert(ok(l, a) && ok(l, b));
    assert forall|x: Dot| #[trigger] cov(a, x) == cov(b, x) by { assert((a.seen)(x.dev) == (b.seen)(x.dev)); }
    leaf_exact(l, a, r); leaf_exact(l, b, r); current_exact(l, a, r); current_exact(l, b, r);
    if succeeded(l, a, r) { let c = choose|c: Dot| #[trigger] cov(a, c) && l[c].parents.contains(r); assert(cov(b, c)); }
    if succeeded(l, b, r) { let c = choose|c: Dot| #[trigger] cov(b, c) && l[c].parents.contains(r); assert(cov(a, c)); }
    if purged(l, a, r) { let c = choose|c: Dot| #[trigger] cov(a, c) && l[c].purge && above(l, r, c); assert(cov(b, c)); }
    if purged(l, b, r) { let c = choose|c: Dot| #[trigger] cov(b, c) && l[c].purge && above(l, r, c); assert(cov(a, c)); }
    assert((forall|x: Dot| #[trigger] cov(a, x) ==> !above(l, r, x)) == (forall|x: Dot| #[trigger] cov(b, x) ==> !above(l, r, x)));
}

/// 定理 5：两台设备互换一次快照后，连历史都完全相同（合并与先后无关）
pub proof fn exchange(l: Log, a: State, b: State, c1: int, c2: int)
    requires forall|r: Dot| #[trigger] a.held.contains(r) ==> cov(a, r), forall|r: Dot| #[trigger] b.held.contains(r) ==> cov(b, r),
    ensures merged(l, a, b, c1).held == merged(l, b, a, c2).held, same_seen(merged(l, a, b, c1), merged(l, b, a, c2)),
{
    assert(raw_held(a, b) =~= raw_held(b, a));
}

/// 定理 6：重复收到同一份快照没有任何影响
pub proof fn repeat(l: Log, a: State, m: State, c1: int, c2: int)
    requires log_ok(l), ok(l, a), ok(l, m), c1 >= a.clock, forall|r: Dot| #[trigger] m.held.contains(r) && !cov(a, r) ==> l[r].t <= c1,
    ensures
        same_seen(merged(l, merged(l, a, m, c1), m, c2), merged(l, a, m, c1)),
        merged(l, merged(l, a, m, c1), m, c2).held == merged(l, a, m, c1).held,
{
    merge_ok(l, a, m, c1);
    let z = merged(l, a, m, c1);
    let u = raw_held(a, m);
    assert(forall|r: Dot| #[trigger] cov(z, r) <==> cov(a, r) || cov(m, r));
    assert(raw_held(z, m) =~= z.held) by {
        assert forall|r: Dot| #[trigger] z.held.contains(r) implies raw_held(z, m).contains(r) by { assert(u.contains(r)); }
    }
}

/// 定理 7：见过的永远不会退回去，彻底删除的内容因此永远不会复活
pub proof fn no_resurrection(t: Seq<World>, i: int, j: int, d: int, q: Dot, r: Dot)
    requires run(t), 0 <= i <= j < t.len(), cov((t[i].st)(d), q), t[i].log[q].purge, t[i].log.dom().contains(r), above(t[i].log, r, q),
    ensures cov((t[j].st)(d), q), !(t[j].st)(d).held.contains(r),
{
    seen_grows(t, i, j, d, q);
    always_ok(t, i);
    assert(ok(t[i].log, (t[i].st)(d)));
    log_kept(t, i, j, q);
    log_kept(t, i, j, r);
    always_ok(t, j);
    assert(ok(t[j].log, (t[j].st)(d)));
    assert(above(t[j].log, r, q));
    if (t[j].st)(d).held.contains(r) { assert(purged(t[j].log, (t[j].st)(d), r)); }
}
proof fn seen_grows(t: Seq<World>, i: int, j: int, d: int, q: Dot)
    requires run(t), 0 <= i <= j < t.len(), cov((t[i].st)(d), q),
    ensures cov((t[j].st)(d), q),
    decreases j - i,
{
    if i < j {
        seen_grows(t, i, j - 1, d, q);
        let (w, v) = (t[j - 1], t[j]);
        assert(next(t[j - 1], t[j - 1 + 1]));
        if exists|e: int, x: Info| write(w, v, e, x) { let (e, x) = choose|e: int, x: Info| write(w, v, e, x); if e != d { assert((v.st)(d) == (w.st)(d)); } }
        else if exists|e: int, m: State| receive(w, v, e, m) { let (e, m) = choose|e: int, m: State| receive(w, v, e, m); if e != d { assert((v.st)(d) == (w.st)(d)); } }
    }
}
proof fn log_kept(t: Seq<World>, i: int, j: int, r: Dot)
    requires run(t), 0 <= i <= j < t.len(), t[i].log.dom().contains(r),
    ensures t[j].log.dom().contains(r), t[j].log[r] == t[i].log[r],
    decreases j - i,
{
    if i < j {
        log_kept(t, i, j - 1, r);
        always_ok(t, j - 1);
        let (w, v) = (t[j - 1], t[j]);
        assert(next(t[j - 1], t[j - 1 + 1]));
        if exists|e: int, x: Info| write(w, v, e, x) {
            let (e, x) = choose|e: int, x: Info| write(w, v, e, x);
            assert(cov((w.st)(r.dev), r));
        }
    }
}

/// 定理 8：新写的一条立即成为当前内容，并取代写入者看过的那些
pub proof fn write_wins(w: World, v: World, d: int, i: Info)
    requires world_ok(w), write(w, v, d, i),
    ensures ({
        let n = Dot { dev: d, seq: ((w.st)(d).seen)(d) + 1 };
        &&& current(v.log, (v.st)(d), n)
        &&& forall|p: Dot| #[trigger] i.parents.contains(p) ==> !leaf(v.log, (v.st)(d), p)
    }),
{
    write_ok(w, v, d, i);
    let (a, z, l) = ((w.st)(d), (v.st)(d), v.log);
    let n = Dot { dev: d, seq: (a.seen)(d) + 1 };
    assert(ok(l, z) && ok(w.log, a));
    assert(cov(z, n));
    let m = top_is_held(l, z, n);
    if m != n { assert(a.held.contains(m)); assert(w.log[m].t <= a.clock); assert(cov(a, m)); }
    assert forall|x: Dot| #[trigger] z.held.contains(x) implies !above(l, n, x) by { assert(cov(z, x)); }
    assert forall|p: Dot| #[trigger] i.parents.contains(p) implies !leaf(l, z, p) by { leaf_exact(l, z, p); assert(succeeded(l, z, p)); }
}

// ---------------------------------------------------------------- 代码与模型的对应

/// 定理 9：只发「对方向量之外的修订 + 自己还持有哪些」就等于发了完整快照。
/// `theirs` 是接收方早先报出的向量，可以是过时的
pub proof fn delta_is_enough(a: State, m: State, theirs: spec_fn(int) -> nat, revs: Set<Dot>)
    requires forall|d: int| #[trigger] theirs(d) <= (a.seen)(d), revs =~= m.held.filter(|r: Dot| r.seq > theirs(r.dev)), forall|r: Dot| #[trigger] m.held.contains(r) ==> cov(m, r),
        forall|r: Dot| #[trigger] a.held.contains(r) ==> cov(a, r),
    ensures
        raw_held(a, m) =~= a.held.filter(|r: Dot| m.held.contains(r) || r.seq > (m.seen)(r.dev)).union(revs.filter(|r: Dot| r.seq > (a.seen)(r.dev))),
{
    assert forall|r: Dot| #[trigger] m.held.contains(r) && !cov(a, r) implies revs.contains(r) by { assert(cov(m, r)); assert(theirs(r.dev) <= (a.seen)(r.dev)); }
}

/// 定理 11：修订没有增减的条目不必重新清理，结果一样
pub proof fn untouched_is_clean(l: Log, a: State, u: Set<Dot>, item: int, r: Dot)
    requires log_ok(l), ok(l, a), u.contains(r), l[r].item == item,
        forall|x: Dot| #[trigger] u.contains(x) ==> l.dom().contains(x),
        forall|x: Dot| l[x].item == item ==> #[trigger] u.contains(x) == a.held.contains(x),
    ensures kept(l, u, r),
{
    let h = a.held;
    assert(h.contains(r) && compact(l, h).contains(r));
    assert(newer(l, u, r) =~= newer(l, h, r));
    if has_child(l, u, r) { let c = choose|c: Dot| #[trigger] u.contains(c) && l[c].parents.contains(r); assert(above(l, r, c)); assert(h.contains(c)); }
    if dominated(l, u, r) { let q = choose|q: Dot| #[trigger] u.contains(q) && l[q].purge && above(l, r, q); assert(h.contains(q)); }
    if has_purge(l, h, item) { let q = choose|q: Dot| #[trigger] h.contains(q) && l[q].purge && l[q].item == item; assert(u.contains(q)); }
}

/// 一段修订列表如实表示集合 s 中某个条目的全部修订，从新到旧
pub open spec fn shows(l: Log, s: Set<Dot>, item: int, n: Seq<Node>, dots: Seq<Dot>) -> bool {
    &&& n.len() == dots.len()
    &&& forall|i: int| 0 <= i < dots.len() ==> s.contains(#[trigger] dots[i]) && l[dots[i]].item == item && n[i].purge == l[dots[i]].purge
    &&& forall|r: Dot| #[trigger] s.contains(r) && l[r].item == item ==> dots.contains(r)
    &&& forall|i: int, j: int| 0 <= i < j < dots.len() ==> lt(l, #[trigger] dots[j], #[trigger] dots[i])
    &&& forall|i: int, j: int| 0 <= i < dots.len() && 0 <= j < dots.len() ==>
        (#[trigger] l[dots[j]].parents.contains(#[trigger] dots[i]) <==> exists|k: int| 0 <= k < n[j].parents@.len() && #[trigger] n[j].parents@[k] == n[i].id)
}

/// 定理 10：merge::plan 算出来的，正是模型里的清理规则
pub proof fn plan_matches_model(l: Log, s: Set<Dot>, item: int, n: Seq<Node>, dots: Seq<Dot>, i: int)
    requires shows(l, s, item, n, dots), 0 <= i < n.len(), forall|a: Dot, b: Dot| s.contains(a) && #[trigger] l[a].parents.contains(b) ==> l[b].item == l[a].item,
    ensures node_kept(n, i) == kept(l, s, dots[i]), node_has_child(n, i) == has_child(l, s, dots[i]),
{
    let r = dots[i];
    assert(s.contains(r));
    if has_child(l, s, r) {
        let c = choose|c: Dot| #[trigger] s.contains(c) && l[c].parents.contains(r);
        assert(dots.contains(c));
        let j = choose|j: int| 0 <= j < dots.len() && dots[j] == c;
        assert(l[dots[j]].parents.contains(dots[i]));
    }
    if node_has_child(n, i) {
        let (j, k) = choose|j: int, k: int| 0 <= j < n.len() && 0 <= k < n[j].parents@.len() && #[trigger] n[j].parents@[k] == n[i].id;
        assert(l[dots[j]].parents.contains(dots[i]));
        assert(s.contains(dots[j]));
    }
    if has_purge(l, s, item) {
        let q = choose|q: Dot| #[trigger] s.contains(q) && l[q].purge && l[q].item == item;
        assert(dots.contains(q));
        let j = choose|j: int| 0 <= j < dots.len() && dots[j] == q;
        assert(n[j].purge);
    }
    if exists|j: int| 0 <= j < n.len() && (#[trigger] n[j]).purge { let j = choose|j: int| 0 <= j < n.len() && (#[trigger] n[j]).purge; assert(s.contains(dots[j])); assert(l[dots[j]].purge); }
    if dominated(l, s, r) {
        let q = choose|q: Dot| #[trigger] s.contains(q) && l[q].purge && above(l, r, q);
        assert(dots.contains(q));
        let j = choose|j: int| 0 <= j < dots.len() && dots[j] == q;
        if j > i { assert(lt(l, dots[j], dots[i])); }
        assert(n[j].purge);
    }
    if node_purged(n, i) { let j = choose|j: int| 0 <= j < i && (#[trigger] n[j]).purge; assert(s.contains(dots[j])); assert(lt(l, dots[i], dots[j])); }
    let front = dots.take(i);
    assert(front.no_duplicates()) by { assert forall|x: int, y: int| 0 <= x < y < i implies front[x] != front[y] by { assert(lt(l, dots[y], dots[x])); } }
    front.unique_seq_to_set();
    assert(newer(l, s, r) =~= front.to_set()) by {
        assert forall|x: Dot| #[trigger] newer(l, s, r).contains(x) == front.to_set().contains(x) by {
            if s.contains(x) && above(l, r, x) {
                assert(dots.contains(x));
                let j = choose|j: int| 0 <= j < dots.len() && dots[j] == x;
                if j > i { assert(lt(l, dots[j], dots[i])); }
                assert(front[j] == x);
            }
            if front.contains(x) { let j = choose|j: int| 0 <= j < front.len() && front[j] == x; assert(s.contains(dots[j])); assert(lt(l, dots[i], dots[j])); }
        }
    }
}

} // verus!
