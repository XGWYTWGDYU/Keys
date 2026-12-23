import SwiftUI

/// 标志：一把立着的钥匙，圆环加两道齿
struct KeyMark: Shape {
    func path(in r: CGRect) -> Path {
        let u = min(r.width / 10, r.height / 20)
        let x = r.midX - 5 * u, y = r.midY - 10 * u
        var p = Path(ellipseIn: .init(x: x, y: y, width: 10 * u, height: 10 * u))
            .subtracting(Path(ellipseIn: .init(x: x + 3 * u, y: y + 3 * u, width: 4 * u, height: 4 * u)))
        for (dx, dy, w, h) in [(3.6, 9.4, 2.8, 10.6), (6.2, 13, 2.8, 2.2), (6.2, 17, 2.8, 2.2)] as [(CGFloat, CGFloat, CGFloat, CGFloat)] {
            p = p.union(Path(CGRect(x: x + dx * u, y: y + dy * u, width: w * u, height: h * u)))
        }
        return p
    }
}
struct KeyLogo: View {
    var body: some View { KeyMark().fill().accessibilityHidden(true) }
}

/// 条目图标：自选的 → 网站自己的 → 登录用首字母、其他类别用类别图标
struct Tile: View {
    var title: String
    var kind = "login"
    var icon = "globe"
    var size: CGFloat = 46
    var site: String? = nil
    /// 自选图标；letter 表示首字母，空为自动
    var symbol = ""
    var tint = ""
    @State private var image: Image?
    @State private var shownSite: String?
    private var side: CGFloat { isMac ? (size * 0.8).rounded() : size }

    static func color(_ tint: String, _ title: String) -> Color {
        if let h = UInt32(tint, radix: 16) { return Color(hex: h) }
        let h = title.unicodeScalars.reduce(UInt32(7)) { ($0 &* 31) &+ $1.value }
        return Color(hex: Ink.tiles[Int(h % UInt32(Ink.tiles.count))])
    }
    /// 浅色底上用黑字
    static func on(_ tint: String) -> Color {
        guard let h = UInt32(tint, radix: 16) else { return .white }
        let l = 0.299 * Double(h >> 16 & 255) + 0.587 * Double(h >> 8 & 255) + 0.114 * Double(h & 255)
        return l > 165 ? Ink.onBrass : .white
    }
    private var wanted: String? { symbol.isEmpty ? site.flatMap { $0.isEmpty ? nil : $0 } : nil }

    var body: some View {
        ZStack {
            if !symbol.isEmpty, symbol != "letter" {
                Self.color(tint, title)
                glyph(symbol).foregroundStyle(Self.on(tint))
            } else if let u = wanted, let i = (shownSite == u ? image : nil) ?? SiteIcons.shared.cached(u) {
                i.resizable().interpolation(.high)
                RoundedRectangle(cornerRadius: side * 0.3, style: .continuous).strokeBorder(Color.primary.opacity(0.1), lineWidth: 1)
            } else if kind == "login" || symbol == "letter", let c = title.first {
                Self.color(tint, title)
                Text(String(c).uppercased()).font(.system(size: side * 0.44, weight: .semibold)).foregroundStyle(Self.on(tint))
            } else if !tint.isEmpty {
                Self.color(tint, title)
                glyph(icon).foregroundStyle(Self.on(tint))
            } else {
                Ink.text
                glyph(icon).foregroundStyle(Ink.bg)
            }
        }
        .frame(width: side, height: side)
        .clipShape(.rect(cornerRadius: side * 0.3, style: .continuous))
        .accessibilityHidden(true)
        .task(id: wanted) {
            guard let u = wanted else { return }
            let i = await SiteIcons.shared.load(u)
            if !Task.isCancelled { image = i; shownSite = u }
        }
    }
    private func glyph(_ n: String) -> some View {
        Image(systemName: n).resizable().scaledToFit().fontWeight(.semibold).frame(width: side * 0.5, height: side * 0.46)
    }
}

/// 数字蓝、符号红，长密码抄写时不易看错
func colored(_ s: String) -> AttributedString {
    var out = AttributedString()
    for ch in s {
        var a = AttributedString(String(ch))
        a.foregroundColor = ch.isNumber ? Ink.blue : ch.isLetter ? Ink.text : Ink.bad
        out += a
    }
    return out
}
func grouped(_ number: String) -> String {
    let d = number.filter { !$0.isWhitespace }
    return stride(from: 0, to: d.count, by: 4).map { i in
        String(d[d.index(d.startIndex, offsetBy: i)..<d.index(d.startIndex, offsetBy: min(i + 4, d.count))])
    }.joined(separator: " ")
}

struct StrengthBar: View {
    var score: Int
    static let words = ["很弱", "弱", "一般", "强", "很强"]
    var color: Color { score < 2 ? Ink.bad : score == 2 ? Color(light: 0xB7791F, dark: 0xF2B84B) : Ink.good }
    var body: some View {
        HStack(spacing: 5) {
            ForEach(0..<4, id: \.self) { i in
                Capsule().fill(i < max(1, score) ? color : Ink.line).frame(height: 4)
            }
            Text(Self.words[min(4, max(0, score))]).font(.footnote.weight(.semibold)).foregroundStyle(color).frame(width: 36, alignment: .trailing)
        }
        .animation(.quick, value: score)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("强度：\(Self.words[min(4, max(0, score))])")
    }
}

/// 会自己跳动的验证码
struct OtpView: View {
    var secret: String
    var size: CGFloat = isMac ? 22 : 26
    @State private var totp: Totp?
    @State private var invalid = false
    var onCode: (String) -> Void = { _ in }

    var body: some View {
        TimelineView(.periodic(from: .now, by: 1)) { t in
            HStack(spacing: 12) {
                if let totp {
                    let half = totp.code.count / 2
                    Text(totp.code.prefix(half) + " " + totp.code.suffix(totp.code.count - half))
                        .font(.system(size: size, weight: .medium, design: .monospaced))
                        .contentTransition(.numericText())
                    let left = totp.period - Int(t.date.timeIntervalSince1970) % totp.period
                    ZStack {
                        Circle().stroke(Ink.line, lineWidth: 3)
                        Circle().trim(from: 0, to: Double(left) / Double(totp.period)).stroke(left <= 5 ? Ink.bad : Ink.text, style: .init(lineWidth: 3, lineCap: .round)).rotationEffect(.degrees(-90))
                    }
                    .frame(width: 18, height: 18)
                    .accessibilityLabel("剩余 \(left) 秒")
                } else if invalid {
                    Text("密钥格式不正确").foregroundStyle(Ink.bad)
                }
            }
            .onChange(of: t.date, initial: true) { load() }
        }
        .frame(minHeight: size * 1.25) // 验证码算出来之前先占好位置
    }
    private func load() {
        Task {
            do {
                let t: Totp = try await KeysCore.shared.call("totp", ["secret": secret])
                if t.code != totp?.code { withAnimation(.quick) { totp = t }; onCode(t.code) }
            } catch { invalid = true }
        }
    }
}

struct CardFace: View {
    var title: String, number: String, holder: String, expires: String
    var masked = true
    var color = ""
    private var tint: Color {
        if let h = UInt32(color, radix: 16) { return Color(hex: h) }
        let h = title.unicodeScalars.reduce(UInt32(11)) { ($0 &* 33) &+ $1.value }
        return Color(hex: Ink.tiles[Int(h % UInt32(Ink.tiles.count))])
    }
    var network: String {
        let n = number.filter(\.isNumber)
        if n.hasPrefix("62") { return "银联" }
        if n.hasPrefix("4") { return "VISA" }
        if let p = Int(n.prefix(2)), (51...55).contains(p) || (22...27).contains(p) { return "Mastercard" }
        if n.hasPrefix("34") || n.hasPrefix("37") { return "Amex" }
        if n.hasPrefix("35") { return "JCB" }
        return ""
    }
    var body: some View {
        VStack(alignment: .leading) {
            HStack(alignment: .top) {
                Text(title).font(.system(size: pt(19), weight: .semibold)).lineLimit(1)
                Spacer()
                Text(network).font(.system(size: pt(15), weight: .semibold)).italic()
            }
            Spacer()
            let n = number.filter(\.isNumber)
            Text(masked ? "••••  ••••  ••••  \(n.suffix(4))" : grouped(n))
                .font(.system(size: pt(21), weight: .medium, design: .monospaced)).minimumScaleFactor(0.6).lineLimit(1)
            Spacer().frame(height: 14)
            HStack {
                Text(holder.isEmpty ? " " : holder.uppercased()).lineLimit(1)
                Spacer()
                Text(expires)
            }
            .font(.system(size: pt(13), weight: .medium)).opacity(0.85)
        }
        .foregroundStyle(Tile.on(color))
        .padding(20)
        .frame(maxWidth: 420)
        .aspectRatio(1.586, contentMode: .fit)
        .background {
            ZStack(alignment: .bottomTrailing) {
                tint
                KeyLogo().foregroundStyle(Tile.on(color).opacity(0.1)).frame(width: 130, height: 260).rotationEffect(.degrees(38)).offset(x: 20, y: 70)
            }
        }
        .clipShape(.rect(cornerRadius: rd(22), style: .continuous))
        .accessibilityElement(children: .combine)
    }
}

struct Empty: View {
    var icon: String, title: String, text = ""
    var body: some View {
        VStack(spacing: 10) {
            Image(systemName: icon).font(.system(size: pt(30), weight: .medium)).foregroundStyle(Ink.sub).padding(.bottom, 4)
            Text(title).font(.system(size: pt(19), weight: .semibold))
            if !text.isEmpty { Text(text).font(.subheadline).foregroundStyle(Ink.sub).multilineTextAlignment(.center) }
        }
        .padding(40).frame(maxWidth: .infinity)
    }
}

struct SectionTitle: View {
    var text: String
    init(_ t: String) { text = t }
    var body: some View {
        Text(text).font(.system(size: pt(14), weight: .semibold)).foregroundStyle(Ink.sub)
            .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 6).padding(.top, 8)
            .accessibilityAddTraits(.isHeader)
    }
}

struct SwitchRow: View {
    var title: String
    @Binding var on: Bool
    var body: some View {
        HStack {
            Text(title); Spacer()
            Toggle(title, isOn: $on).labelsHidden()
            #if os(macOS)
                .toggleStyle(InkSwitch())
            #else
                .toggleStyle(.switch).tint(Ink.good)
            #endif
        }
            .font(.system(size: pt(17))).padding(.horizontal, 18).frame(minHeight: ht(56))
    }
}

struct SecretInput: View {
    var prompt: String
    @Binding var text: String
    var submit: () -> Void = {}
    @State private var shown = false
    @FocusState private var focus: Bool
    var auto = false
    var body: some View {
        HStack {
            Group {
                if shown { TextField(prompt, text: $text).plainInput() } else { SecureField(prompt, text: $text) }
            }
            .focused($focus).textFieldStyle(.plain).font(.system(size: pt(17))).onSubmit(submit).submitLabel(.go).accessibilityLabel(prompt)
            Button { shown.toggle() } label: { Image(systemName: shown ? "eye.slash" : "eye").foregroundStyle(Ink.sub).frame(width: 40, height: ht(44)).contentShape(.rect) }
                .buttonStyle(.plain).accessibilityLabel(shown ? "隐藏" : "显示")
        }
        .padding(.leading, isMac ? 14 : 18).padding(.trailing, isMac ? 2 : 8).frame(minHeight: ht(54)).block(18)
        .contentShape(.rect).onTapGesture { focus = true }
        .onAppear { if auto { focus = true } }
    }
}
struct Input: View {
    var prompt: String
    @Binding var text: String
    var kind = "text"
    @FocusState private var focus: Bool
    var body: some View {
        TextField(prompt, text: $text).textFieldStyle(.plain).plainInput().keyboard(for: kind).focused($focus).accessibilityLabel(prompt)
            .font(.system(size: pt(17))).padding(.horizontal, isMac ? 14 : 18).frame(minHeight: ht(54)).block(18)
            .contentShape(.rect).onTapGesture { focus = true }
    }
}
