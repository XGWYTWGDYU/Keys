import SwiftUI

extension Color {
    init(light: UInt32, dark: UInt32) {
        #if os(iOS)
        self.init(uiColor: UIColor { UIColor(Color(hex: $0.userInterfaceStyle == .dark ? dark : light)) })
        #else
        self.init(nsColor: NSColor(name: nil) { NSColor(Color(hex: $0.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua ? dark : light)) })
        #endif
    }
    init(hex: UInt32) {
        self.init(.sRGB, red: Double(hex >> 16 & 255) / 255, green: Double(hex >> 8 & 255) / 255, blue: Double(hex & 255) / 255)
    }
}

/// 黑、白，加一抹黄铜钥匙的黄。黄色只做填充，不做文字。
enum Ink {
    static let bg = Color(light: 0xFFFFFF, dark: 0x0B0B0C)
    static let card = Color(light: 0xF3F3F4, dark: 0x19191B)
    static let raised = Color(light: 0xFFFFFF, dark: 0x262629)
    static let text = Color(light: 0x0B0B0C, dark: 0xF4F4F5)
    static let sub = Color(light: 0x6B6B70, dark: 0x9A9AA0)
    static let line = Color(light: 0xE4E4E7, dark: 0x2C2C30)
    static let brass = Color(hex: 0xFFCB2E)
    /// 需要黄色当前景时用：浅色背景上压深一些才看得清
    static let accent = Color(light: 0xD19000, dark: 0xFFCB2E)
    static let onBrass = Color(hex: 0x0B0B0C)
    static let bad = Color(light: 0xD1342F, dark: 0xFF6B62)
    static let good = Color(light: 0x17814F, dark: 0x4CC38A)
    static let blue = Color(light: 0x2563EB, dark: 0x7AA7FF)
    static let tiles: [UInt32] = [0x2F5DE0, 0xC2410C, 0x0F766E, 0x9D2B6B, 0x4D5B2A, 0x5B3FC4, 0x8A5A12, 0x334155]
}

/// 手机上用手指点，Mac 上用鼠标点：同一份界面，两套疏密。数值以手机为准，Mac 上换算。
#if os(macOS)
let isMac = true
func pt(_ n: CGFloat) -> CGFloat { n >= 24 ? (n * 0.78).rounded() : n >= 18 ? (n * 0.82).rounded() : n >= 17 ? 14 : n >= 15 ? 13 : n >= 14 ? 12 : n >= 12 ? 11 : 10 }
func ht(_ n: CGFloat) -> CGFloat { (n * 0.72).rounded() }
func rd(_ n: CGFloat) -> CGFloat { (n * 0.6).rounded() }
#else
let isMac = false
func pt(_ n: CGFloat) -> CGFloat { n }
func ht(_ n: CGFloat) -> CGFloat { n }
func rd(_ n: CGFloat) -> CGFloat { n }
#endif

extension EnvironmentValues {
    /// 大按钮是否撑满一行。Mac 的宽页面里按钮只占自己需要的宽度
    @Entry var fillButtons = true
}

extension Animation {
    static let quick = Animation.spring(duration: 0.28, bounce: 0.12)
}

struct PressStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed ? 0.97 : 1)
            .opacity(configuration.isPressed ? 0.75 : 1)
            .animation(.quick, value: configuration.isPressed)
    }
}

struct BigButton: ButtonStyle {
    enum Kind { case ink, brass, quiet, danger }
    var kind: Kind = .ink
    @Environment(\.isEnabled) private var enabled
    @Environment(\.fillButtons) private var fill
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: pt(17), weight: .semibold))
            .padding(.horizontal, 18).frame(maxWidth: fill ? .infinity : nil, minHeight: ht(54))
            .foregroundStyle(fg)
            .background(bg, in: .rect(cornerRadius: rd(18), style: .continuous))
            .opacity(enabled ? (configuration.isPressed ? 0.8 : 1) : 0.35)
            .scaleEffect(configuration.isPressed ? 0.98 : 1)
            .animation(.quick, value: configuration.isPressed)
            .contentShape(.rect)
    }
    private var fg: Color {
        switch kind { case .ink: Ink.bg; case .brass: Ink.onBrass; case .quiet: Ink.text; case .danger: Ink.bad }
    }
    private var bg: Color {
        switch kind { case .ink: Ink.text; case .brass: Ink.brass; case .quiet, .danger: Ink.card }
    }
}

extension View {
    func block(_ r: CGFloat = 20) -> some View {
        background(Ink.card, in: .rect(cornerRadius: rd(r), style: .continuous))
    }
    /// Mac 的弹窗不会自己撑开，也不能下滑关闭：给它尺寸，需要时补一个关闭按钮（Esc 同效）
    @ViewBuilder func macSheet(_ w: CGFloat, _ h: CGFloat, close: Bool = true) -> some View {
        #if os(macOS)
        environment(\.pushed, false).frame(width: w, height: h).background(Ink.bg).overlay(alignment: .topTrailing) { if close { SheetClose().padding(12) } }
        #else
        self
        #endif
    }
    /// 标题栏是透明的：内容一直铺到窗口顶端，不留空白
    @ViewBuilder func underTitleBar() -> some View {
        #if os(macOS)
        ignoresSafeArea(.container, edges: .top)
        #else
        self
        #endif
    }
    func inlineTitle(_ t: String) -> some View {
        #if os(iOS)
        navigationTitle(t).navigationBarTitleDisplayMode(.inline)
        #else
        self // 系统标题会撑出一条工具栏，Mac 上标题由内容自己画
        #endif
    }
    /// Mac 的窗口工具栏会浮到侧栏上方：在内容自己的顶部放返回和操作
    @ViewBuilder func macBar<A: View>(_ title: String = "", @ViewBuilder actions: () -> A) -> some View {
        #if os(macOS)
        modifier(MacBar(title: title, actions: actions()))
        #else
        self
        #endif
    }
    /// 弹窗的标题、取消和确认
    func sheetBar(_ title: String, cancel: (() -> Void)? = nil, confirm: String = "", disabled: Bool = false, action: (() -> Void)? = nil) -> some View {
        #if os(macOS)
        macBar(title) {
            if let cancel { Button("取消", action: cancel).keyboardShortcut(.cancelAction) }
            if let action { Button(confirm, action: action).buttonStyle(BarButton(solid: true)).disabled(disabled).keyboardShortcut(.defaultAction) }
        }
        #else
        inlineTitle(title).toolbar {
            if let cancel { ToolbarItem(placement: .cancellationAction) { Button("取消", action: cancel) } }
            if let action { ToolbarItem(placement: .confirmationAction) { Button(confirm, action: action).fontWeight(.semibold).disabled(disabled) } }
        }
        #endif
    }
    func asciiCaps() -> some View {
        #if os(iOS)
        self.textInputAutocapitalization(.characters).keyboardType(.asciiCapable)
        #else
        self
        #endif
    }
    func plainInput() -> some View {
        self.autocorrectionDisabled()
        #if os(iOS)
            .textInputAutocapitalization(.never)
        #endif
    }
    func keyboard(for kind: String) -> some View {
        #if os(iOS)
        self.keyboardType(kind == "email" ? .emailAddress : kind == "url" ? .URL : kind == "phone" ? .phonePad : kind == "number" || kind == "month" || kind == "date" ? .numbersAndPunctuation : .default)
        #else
        self
        #endif
    }
}

extension EnvironmentValues {
    /// 是否从上一页推进来（决定 Mac 上要不要返回键）
    @Entry var pushed = false
}

#if os(macOS)
struct MacBar<A: View>: ViewModifier {
    var title: String
    var actions: A
    @Environment(\.pushed) private var pushed
    @Environment(\.dismiss) private var dismiss
    func body(content: Content) -> some View {
        content.navigationBarBackButtonHidden().safeAreaInset(edge: .top, spacing: 0) {
            HStack(spacing: 6) {
                if pushed { Button { dismiss() } label: { Image(systemName: "chevron.left") }.accessibilityLabel("返回").keyboardShortcut("[") }
                Text(title).font(.system(size: 15, weight: .semibold)).lineLimit(1)
                Spacer()
                actions
            }
            .buttonStyle(BarButton()).padding(.horizontal, 14).frame(height: 44).background(Ink.bg)
        }
    }
}
struct BarButton: ButtonStyle {
    var solid = false
    @State private var over = false
    @Environment(\.isEnabled) private var enabled
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.font(.system(size: 13, weight: .semibold)).foregroundStyle(solid ? Ink.bg : Ink.text)
            .padding(.horizontal, 9).frame(minWidth: 30, minHeight: 28)
            .background(solid ? Ink.text : over || configuration.isPressed ? Ink.card : .clear, in: .rect(cornerRadius: 8, style: .continuous))
            .opacity(enabled ? (solid && configuration.isPressed ? 0.8 : 1) : 0.35)
            .contentShape(.rect).onHover { over = $0 }
    }
}
/// 系统开关在窗口失焦时一律变灰，分不清开没开
struct InkSwitch: ToggleStyle {
    func makeBody(configuration: Configuration) -> some View {
        Button { withAnimation(.quick) { configuration.isOn.toggle() } } label: {
            Capsule().fill(configuration.isOn ? Ink.good : Ink.line).frame(width: 36, height: 21)
                .overlay(alignment: configuration.isOn ? .trailing : .leading) { Circle().fill(.white).padding(2) }
        }
        .buttonStyle(.plain)
    }
}
struct SheetClose: View {
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        Button { dismiss() } label: { Image(systemName: "xmark").font(.system(size: 11, weight: .semibold)).foregroundStyle(Ink.sub).frame(width: 26, height: 26).background(Ink.card, in: .circle).contentShape(.circle) }
            .buttonStyle(.plain).keyboardShortcut(.cancelAction).accessibilityLabel("关闭")
    }
}
#endif
