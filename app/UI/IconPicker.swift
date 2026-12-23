import SwiftUI

/// 给条目挑图标和颜色。常用的分组列出，其余按 SF Symbols 的英文名搜索
struct IconPicker: View {
    @Binding var item: Item
    var site: String?
    var fallback: String
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""

    private var symbol: String { item.icon ?? "" }
    private var tint: String { item.color ?? "" }
    private var custom: Binding<Color> {
        Binding(get: { Tile.color(tint, item.title) }, set: { c in
            let r = c.resolve(in: .init())
            func b(_ v: Float) -> Int { Int((min(1, max(0, v)) * 255).rounded()) }
            item.color = String(format: "%02X%02X%02X", b(r.red), b(r.green), b(r.blue))
        })
    }
    private let grid = [GridItem(.adaptive(minimum: isMac ? 40 : 54), spacing: 8)]

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 14) {
                    Tile(title: item.title.isEmpty ? "?" : item.title, kind: item.kind, icon: fallback, size: 84, site: site, symbol: symbol, tint: tint).padding(.vertical, 6)
                    HStack(spacing: 8) {
                        mode("自动", on: symbol.isEmpty) { item.icon = nil }
                        mode("首字母", on: symbol == "letter") { item.icon = "letter" }
                    }
                    if words.isEmpty { palette } // 搜索时让位，键盘不会挡住结果
                    Input(prompt: "搜索图标，例如 购物、game", text: $query).padding(.top, 8)
                    if words.isEmpty {
                        ForEach(Self.groups, id: \.0) { g in
                            SectionTitle(g.0)
                            LazyVGrid(columns: grid, spacing: 8) { ForEach(g.1, id: \.0) { cellFor($0.0, $0.1) } }
                        }
                    } else if found.isEmpty {
                        Empty(icon: "magnifyingglass", title: "没有找到", text: "换个词，或用英文名")
                    } else {
                        LazyVGrid(columns: grid, spacing: 8) { ForEach(found, id: \.self) { cellFor($0, $0) } }
                    }
                }
                .padding(20)
            }
            .scrollDismissesKeyboard(.interactively)
            .background(Ink.bg).foregroundStyle(Ink.text)
            .sheetBar("图标", confirm: "完成") { dismiss() }
        }
    }
    @ViewBuilder private var palette: some View {
        SectionTitle("颜色")
        LazyVGrid(columns: grid, spacing: 8) {
            dot(nil)
            ForEach(Self.colors, id: \.self) { dot($0) }
            ColorPicker("其他颜色", selection: custom, supportsOpacity: false).labelsHidden().frame(width: cell, height: cell)
        }
        if site != nil, symbol.isEmpty { Note("颜色在取不到网站图标时使用。") }
    }
    private var cell: CGFloat { isMac ? 38 : 52 }
    private func mode(_ t: String, on: Bool, _ act: @escaping () -> Void) -> some View {
        Button(action: act) { Text(t).font(.system(size: pt(16), weight: .semibold)).foregroundStyle(on ? Ink.bg : Ink.text).frame(maxWidth: .infinity, minHeight: ht(46)).background(on ? Ink.text : Ink.card, in: .rect(cornerRadius: rd(16), style: .continuous)) }
            .buttonStyle(PressStyle()).accessibilityAddTraits(on ? .isSelected : [])
    }
    private func dot(_ c: String?) -> some View {
        let on = (c ?? "") == tint
        return Button { item.color = c } label: {
            ZStack {
                if let c { Circle().fill(Tile.color(c, "")) } else { Circle().strokeBorder(Ink.line, lineWidth: 2); Text("自动").font(.system(size: pt(12), weight: .semibold)).minimumScaleFactor(0.7).lineLimit(1) }
                if on, let c { Image(systemName: "checkmark").font(.system(size: pt(16), weight: .semibold)).foregroundStyle(Tile.on(c)) }
            }
            .padding(5).overlay { if on { Circle().strokeBorder(Ink.text, lineWidth: 2) } }
            .frame(width: cell, height: cell).contentShape(.circle)
        }
        .buttonStyle(PressStyle()).accessibilityLabel(c.map { "颜色 \($0)" } ?? "自动颜色").accessibilityAddTraits(on ? .isSelected : [])
    }
    private func cellFor(_ n: String, _ label: String) -> some View {
        let on = symbol == n
        return Button { item.icon = n; Platform.haptic() } label: {
            Image(systemName: n).resizable().scaledToFit().fontWeight(.medium).frame(width: cell * 0.46, height: cell * 0.46)
                .foregroundStyle(on ? Tile.on(tint) : Ink.text).frame(width: cell, height: cell)
                .background(on ? Tile.color(tint, item.title) : Ink.card, in: .rect(cornerRadius: rd(14), style: .continuous)).contentShape(.rect)
        }
        .buttonStyle(PressStyle()).accessibilityLabel(label).accessibilityAddTraits(on ? .isSelected : [])
    }

    private var words: [String] { query.lowercased().split(whereSeparator: { " .".contains($0) }).map(String.init) }
    private var found: [String] {
        let near = Self.groups.flatMap { g in g.1.filter { s in words.allSatisfy { g.0.contains($0) || s.0.contains($0) || s.1.contains($0) } }.map(\.0) }
        let seen = Set(near)
        return near + Self.all.lazy.filter { n in !seen.contains(n) && words.allSatisfy { n.contains($0) } }.prefix(240)
    }
    static let all: [String] = Bundle.main.url(forResource: "symbols", withExtension: "txt").flatMap { try? String(contentsOf: $0, encoding: .utf8) }?.split(separator: "\n").map(String.init) ?? []
    static let colors = ["2F5DE0", "0EA5E9", "0F766E", "17814F", "4D5B2A", "FFCB2E", "F59E0B", "C2410C", "D1342F", "E11D74", "9D2B6B", "5B3FC4", "8A5A12", "334155", "0B0B0C", "D4D4D8"]
    static let groups: [(String, [(String, String)])] = [
        ("常用", "globe 网站,star.fill 星,heart.fill 心,bookmark.fill 书签,flag.fill 旗,bell.fill 铃,tag.fill 标签,pin.fill 图钉,bolt.fill 闪电,flame.fill 火,sparkles 闪光,crown.fill 皇冠"),
        ("安全", "key.fill 钥匙,lock.fill 锁,lock.shield.fill 防护,shield.fill 盾牌,key.horizontal.fill 密钥,eye.slash.fill 隐藏,hand.raised.fill 隐私,checkmark.seal.fill 认证"),
        ("钱", "creditcard.fill 银行卡,banknote.fill 钞票,building.columns.fill 银行,yensign.circle.fill 人民币,dollarsign.circle.fill 美元,bitcoinsign.circle.fill 比特币,chart.line.uptrend.xyaxis 股票,wallet.bifold.fill 钱包"),
        ("购物", "cart.fill 购物车,bag.fill 购物袋,basket.fill 篮子,gift.fill 礼物,shippingbox.fill 快递,storefront.fill 商店,tshirt.fill 衣服,barcode 条码"),
        ("社交", "text.bubble.fill 消息,bubble.left.and.bubble.right.fill 聊天,person.fill 人,person.2.fill 朋友,phone.fill 电话,envelope.fill 邮件,at 邮箱,camera.fill 相机,photo.fill 照片"),
        ("娱乐", "gamecontroller.fill 游戏,play.rectangle.fill 视频,tv.fill 电视,music.note 音乐,headphones 耳机,film.fill 电影,ticket.fill 门票,book.fill 书,theatermasks.fill 戏剧,mic.fill 播客"),
        ("工作", "briefcase.fill 工作,folder.fill 文件夹,doc.fill 文档,calendar 日历,checklist 清单,chart.bar.fill 图表,printer.fill 打印,graduationcap.fill 学校,pencil 笔,building.2.fill 公司"),
        ("技术", "terminal.fill 终端,server.rack 服务器,cloud.fill 云,wifi 无线网,network 网络,cpu.fill 芯片,externaldrive.fill 硬盘,desktopcomputer 电脑,candybarphone 手机,chevron.left.forwardslash.chevron.right 代码,hammer.fill 开发,wrench.and.screwdriver.fill 工具,cylinder.split.1x2.fill 数据库,ladybug.fill 调试"),
        ("出行", "airplane 飞机,car.fill 汽车,tram.fill 地铁,bicycle 自行车,bus.fill 公交,fuelpump.fill 加油,bed.double.fill 酒店,map.fill 地图,location.fill 定位,suitcase.fill 行李"),
        ("生活", "house.fill 家,fork.knife 餐饮,cup.and.saucer.fill 咖啡,cross.case.fill 医疗,pills.fill 药,dumbbell.fill 健身,pawprint.fill 宠物,leaf.fill 植物,lightbulb.fill 灯,drop.fill 水,washer.fill 家电,stroller.fill 孩子"),
        ("自然与符号", "sun.max.fill 太阳,moon.fill 月亮,snowflake 雪花,umbrella.fill 雨伞,cat.fill 猫,dog.fill 狗,bird.fill 鸟,fish.fill 鱼,infinity 无限,number 井号,command 命令,atom 原子,puzzlepiece.fill 拼图,die.face.5.fill 骰子"),
    ].map { g in (g.0, g.1.split(separator: ",").map { let p = $0.split(separator: " "); return (String(p[0]), String(p[1])) }) }
}
