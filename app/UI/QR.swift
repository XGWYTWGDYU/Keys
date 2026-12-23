import CoreImage.CIFilterBuiltins
import SwiftUI

struct QRImage: View {
    var text: String
    var body: some View {
        if let i = Self.make(text) {
            Image(decorative: i, scale: 1).interpolation(.none).resizable().scaledToFit().padding(12).background(.white, in: .rect(cornerRadius: rd(18), style: .continuous))
                .accessibilityLabel("二维码")
        }
    }
    static func make(_ s: String) -> CGImage? {
        let f = CIFilter.qrCodeGenerator()
        f.message = Data(s.utf8)
        f.correctionLevel = "M"
        guard let o = f.outputImage else { return nil }
        return CIContext().createCGImage(o, from: o.extent)
    }
}

#if os(iOS)
import AVFoundation
import PhotosUI

struct ScannerSheet: View {
    /// 返回 true 表示内容有效、已处理
    var found: (String) -> Bool
    @State private var photo: PhotosPickerItem?
    @State private var note = ""
    var body: some View {
        ZStack(alignment: .bottom) {
            Color.black.ignoresSafeArea()
            CameraView { s in if !found(s) { note = "这不是需要的二维码" } }.ignoresSafeArea()
            RoundedRectangle(cornerRadius: rd(34), style: .continuous).stroke(Ink.brass, lineWidth: 4).frame(width: 240, height: 240).frame(maxHeight: .infinity)
            VStack(spacing: 14) {
                if !note.isEmpty { Text(note).foregroundStyle(.white).font(.system(size: pt(15), weight: .semibold)) }
                PhotosPicker(selection: $photo, matching: .images) { Text("从照片选择") }.buttonStyle(BigButton(kind: .brass))
            }
            .padding(24)
        }
        .onChange(of: photo) { _, p in
            Task {
                guard let d = try? await p?.loadTransferable(type: Data.self), let img = CIImage(data: d) else { return }
                let codes = CIDetector(ofType: CIDetectorTypeQRCode, context: nil, options: [CIDetectorAccuracy: CIDetectorAccuracyHigh])?.features(in: img).compactMap { ($0 as? CIQRCodeFeature)?.messageString } ?? []
                if !codes.contains(where: found) { note = "图片里没有找到需要的二维码" }
            }
        }
    }
}
private struct CameraView: UIViewRepresentable {
    var found: (String) -> Void
    func makeCoordinator() -> C { C(found) }
    func makeUIView(context: Context) -> V {
        let v = V()
        let c = context.coordinator
        v.preview.videoGravity = .resizeAspectFill
        AVCaptureDevice.requestAccess(for: .video) { ok in
            guard ok, let d = AVCaptureDevice.default(for: .video), let i = try? AVCaptureDeviceInput(device: d) else { return }
            let o = AVCaptureMetadataOutput()
            guard c.session.canAddInput(i), c.session.canAddOutput(o) else { return }
            c.session.addInput(i); c.session.addOutput(o)
            o.setMetadataObjectsDelegate(c, queue: .main)
            o.metadataObjectTypes = [.qr]
            c.session.startRunning()
            DispatchQueue.main.async { v.preview.session = c.session }
        }
        return v
    }
    func updateUIView(_ v: V, context: Context) {}
    static func dismantleUIView(_ v: V, coordinator: C) { DispatchQueue.global().async { coordinator.session.stopRunning() } }
    final class V: UIView {
        override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }
        var preview: AVCaptureVideoPreviewLayer { layer as! AVCaptureVideoPreviewLayer }
    }
    final class C: NSObject, AVCaptureMetadataOutputObjectsDelegate {
        let session = AVCaptureSession()
        var found: (String) -> Void
        private var last = ""
        init(_ f: @escaping (String) -> Void) { found = f }
        func metadataOutput(_ o: AVCaptureMetadataOutput, didOutput m: [AVMetadataObject], from c: AVCaptureConnection) {
            guard let s = (m.first as? AVMetadataMachineReadableCodeObject)?.stringValue, s != last else { return }
            last = s; found(s)
        }
    }
}
#endif
