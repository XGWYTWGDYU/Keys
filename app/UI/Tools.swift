import SwiftUI

struct Recipe: Codable, Equatable {
    var mode = "random", length = 20, digits = true, symbols = true, upper = true, words = 4, separator = "-", capitalize = false
}

struct GeneratorView: View {
    var use: ((String) -> Void)?
    @EnvironmentObject var app: AppState
    @AppStorage("recipe") private var stored = ""
    @State private var r = Recipe()
    @State private var out: Strength?
    @State private var spin = 0

    var body: some View {
        ScrollView {
            VStack(spacing: 14) {
                VStack(spacing: 0) {
                    Text(colored(out?.password ?? "")).font(.system(size: (out?.password?.count ?? 0) > 40 ? pt(20) : pt(28), weight: .medium, design: .monospaced)).multilineTextAlignment(.center)
                        .frame(maxWidth: .infinity, minHeight: ht(170)).padding(20).contentTransition(.numericText()).textSelection(.enabled)
                        .accessibilityIdentifier("generated")
                    StrengthBar(score: out?.score ?? 0).padding(.horizontal, 20).padding(.bottom, 18)
                }
                .block(28)
                HStack(spacing: 10) {
                    Button { spin += 1; roll(); Platform.haptic() } label: { Image(systemName: "arrow.clockwise").rotationEffect(.degrees(Double(spin) * 360)).animation(.spring(duration: 0.5), value: spin).frame(width: ht(54), height: ht(54)).font(.system(size: pt(19), weight: .semibold)).block(18) }
                        .buttonStyle(PressStyle()).accessibilityLabel("换一个")
                    Button(use == nil ? "复制" : "使用这个密码") { if let p = out?.password { if let use { use(p) } else { app.copy(p, "已复制密码") } } }.buttonStyle(BigButton(kind: .brass))
                }
                HStack(spacing: 4) {
                    ForEach([("random", "随机"), ("words", "单词"), ("pin", "数字")], id: \.0) { m in
                        Button { withAnimation(.quick) { r.mode = m.0; if m.0 == "pin" { r.length = 6 } else if m.0 == "random", r.length < 12 { r.length = 20 } } } label: {
                            Text(m.1).font(.system(size: pt(15), weight: .semibold)).frame(maxWidth: .infinity, minHeight: ht(42)).background(r.mode == m.0 ? Ink.raised : .clear, in: .rect(cornerRadius: rd(14), style: .continuous)).contentShape(.rect)
                        }
                        .buttonStyle(.plain).accessibilityAddTraits(r.mode == m.0 ? .isSelected : [])
                    }
                }
                .padding(4).block(18).padding(.top, 8)
                VStack(spacing: 0) {
                    switch r.mode {
                    case "words":
                        count("单词数", $r.words, 3...10); line
                        HStack {
                            Text("分隔"); Spacer()
                            Picker("分隔", selection: $r.separator) { Text("连字符").tag("-"); Text("空格").tag(" "); Text("点").tag("."); Text("下划线").tag("_") }.labelsHidden().tint(Ink.text)
                        }
                        .padding(.leading, 18).padding(.trailing, 6).frame(minHeight: ht(56)); line
                        toggle("首字母大写", $r.capitalize)
                    case "pin": count("位数", $r.length, 4...12)
                    default:
                        count("长度", $r.length, 8...64); line
                        toggle("大写字母", $r.upper); line
                        toggle("数字", $r.digits); line
                        toggle("符号", $r.symbols)
                    }
                }
                .font(.system(size: pt(17))).block()
            }
            .padding(20).frame(maxWidth: 520).frame(maxWidth: .infinity)
        }
        .background(Ink.bg).foregroundStyle(Ink.text).inlineTitle("生成器")
        .onAppear { if let d = stored.data(using: .utf8), let s = try? JSONDecoder().decode(Recipe.self, from: d) { r = s }; roll() }
        .onChange(of: r) { _, n in stored = String(decoding: (try? JSONEncoder().encode(n)) ?? Data(), as: UTF8.self); roll() }
    }
    private var line: some View { Ink.line.frame(height: 1).padding(.leading, 18) }
    private func roll() { Task { if let s: Strength = try? await app.core.call("generate", ["recipe": r.json]) { withAnimation(out == nil ? nil : .quick) { out = s } } } }
    private func toggle(_ t: String, _ b: Binding<Bool>) -> some View { SwitchRow(title: t, on: b) }
    private func count(_ t: String, _ b: Binding<Int>, _ range: ClosedRange<Int>) -> some View {
        HStack(spacing: 16) {
            Text(t); Slider(value: Binding(get: { Double(b.wrappedValue) }, set: { b.wrappedValue = Int($0.rounded()) }), in: Double(range.lowerBound)...Double(range.upperBound)).tint(Ink.text).accessibilityLabel(t)
            Text("\(b.wrappedValue)").font(.system(size: pt(17), weight: .semibold)).monospacedDigit().frame(width: 28, alignment: .trailing)
        }
        .padding(.horizontal, 18).frame(minHeight: ht(60))
    }
}

struct SecurityView: View {
    @EnvironmentObject var app: AppState
    @State private var w: Watchtower?
    @State private var checking = false
    @State private var ask = false

    var body: some View {
        ScrollView {
            if let w {
                VStack(spacing: 14) {
                    VStack(spacing: 6) {
                        Text("\(w.score)").font(.system(size: pt(92), weight: .semibold)).monospacedDigit().contentTransition(.numericText()).tracking(-3)
                        Text(verdict(w)).font(.system(size: pt(17), weight: .semibold))
                    }
                    .foregroundStyle(w.score < 60 ? .white : Ink.onBrass)
                    .frame(maxWidth: .infinity, minHeight: ht(220)).background(w.score < 60 ? Color(hex: 0xC62F2A) : Ink.brass, in: .rect(cornerRadius: rd(32), style: .continuous))
                    .accessibilityElement(children: .combine)

                    Button { ask = true } label: {
                        HStack {
                            VStack(alignment: .leading, spacing: 3) {
                                Text(checking ? "正在比对…" : "检查密码是否泄露").font(.system(size: pt(16), weight: .semibold))
                                Text(w.breach_checked.map { "上次检查 \($0.date.formatted(.relative(presentation: .named)))" } ?? "还没有检查过").font(.system(size: pt(14))).foregroundStyle(Ink.sub)
                            }
                            Spacer()
                            if checking { ProgressView() } else { Image(systemName: "arrow.right").foregroundStyle(Ink.sub) }
                        }
                        .padding(18).block()
                    }
                    .buttonStyle(PressStyle()).disabled(checking)

                    VStack(spacing: 0) {
                        row("已泄露的密码", w.leaked, "出现在公开的泄露数据里，应立即更换。", bad: true)
                        row("重复使用", w.reused, "一处泄露会连累其他账号。", bad: true)
                        row("弱密码", w.weak, "容易被猜出或破解。", bad: true)
                        row("即将到期", w.expiring, "两个月内到期或已过期的卡片和证件。")
                    }
                    .block()
                }
                .padding(20).frame(maxWidth: 620).frame(maxWidth: .infinity)
            }
        }
        .background(Ink.bg).foregroundStyle(Ink.text).inlineTitle("安全检查")
        .task(id: app.revision) { await load() }
        .navigationDestination(for: Issue.self) { IssueView(issue: $0).environment(\.pushed, true) }
        .confirmationDialog("联网检查泄露？", isPresented: $ask, titleVisibility: .visible) {
            Button("开始检查") { Task { await check() } }
        } message: { Text("会向 Have I Been Pwned 发送每个密码哈希的前 5 位。对方无法得知你的密码、账号或网站。") }
    }
    private func verdict(_ w: Watchtower) -> String {
        let n = Set(w.leaked + w.reused + w.weak).count
        return n == 0 ? "没有需要处理的密码" : "\(n) 个密码需要处理"
    }
    private func load() async { if let n: Watchtower = try? await app.core.call("watchtower") { withAnimation(w == nil ? nil : .quick) { w = n } } }

    @ViewBuilder private func row(_ t: String, _ ids: [String], _ why: String, bad: Bool = false) -> some View {
        NavigationLink(value: Issue(title: t, why: why, ids: ids)) {
            HStack {
                Text(t); Spacer()
                Text("\(ids.count)").fontWeight(.semibold).monospacedDigit().foregroundStyle(ids.isEmpty ? Ink.sub : bad ? Ink.bad : Ink.text)
            }
            .font(.system(size: pt(17), weight: .medium)).padding(.horizontal, 18).frame(minHeight: ht(56)).contentShape(.rect)
        }
        .buttonStyle(PressStyle()).disabled(ids.isEmpty)
        if t != "即将到期" { Ink.line.frame(height: 1).padding(.leading, 18) }
    }
    private func check() async {
        checking = true
        defer { checking = false }
        do {
            let prefixes: [String] = try await app.core.call("breach_prefixes")
            var ranges: [String: String] = [:]
            let cfg = URLSessionConfiguration.ephemeral
            cfg.httpAdditionalHeaders = ["Add-Padding": "true", "User-Agent": "password-check"]
            let s = URLSession(configuration: cfg)
            for p in prefixes {
                let (d, resp) = try await s.data(from: URL(string: "https://api.pwnedpasswords.com/range/\(p)")!)
                guard (resp as? HTTPURLResponse)?.statusCode == 200 else { throw URLError(.badServerResponse) }
                ranges[p] = String(decoding: d, as: UTF8.self)
            }
            try await app.core.run("breach_apply", ["ranges": ranges])
            await load()
            app.show("检查完成")
        } catch { app.show("检查没有完成，请确认网络后重试", bad: true) }
    }
}
struct Issue: Hashable { var title: String, why: String, ids: [String] }
struct IssueView: View {
    var issue: Issue
    @EnvironmentObject var app: AppState
    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                Text(issue.why).foregroundStyle(Ink.sub).padding(.horizontal, 20).padding(.vertical, 12)
                ForEach(app.items.filter { issue.ids.contains($0.id) }) { ItemRow(item: $0) }
            }
            .frame(maxWidth: 700).frame(maxWidth: .infinity)
        }
        .background(Ink.bg).inlineTitle(isMac ? "" : issue.title).macBar(issue.title) {}
    }
}
