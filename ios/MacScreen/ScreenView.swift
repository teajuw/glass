import AVFoundation
import SwiftUI

/// Where pictures go: a layer that shows each one as soon as it's given, with Claude's marker
/// over it. Both are in `scene`, so moving or scaling that moves them together.
final class PictureView: UIView {
    private let scene = CALayer()
    private let pictures = AVSampleBufferDisplayLayer()
    private let route = CAShapeLayer()
    private let marker = CALayer()
    /// The picture's own size, to know where in the view it is.
    var pictureSize = CGSize.zero {
        didSet { if pictureSize != oldValue { hideMarker() } }
    }
    /// Safe to use from the session's thread, unlike the view.
    let sink: PictureSink
    /// The size to show the picture at, in pixels.
    var onSize: ((CGSize) -> Void)?

    init() {
        sink = PictureSink(pictures.sampleBufferRenderer)
        super.init(frame: .zero)
        backgroundColor = .black
        accessibilityIdentifier = "picture"
        pictures.videoGravity = .resizeAspect
        scene.addSublayer(pictures)
        layer.addSublayer(scene)

        route.fillColor = nil
        route.strokeColor = UIColor(Palette.working).cgColor
        route.lineWidth = 3
        route.lineCap = .round
        route.lineDashPattern = [1, 7]
        marker.bounds = CGRect(x: 0, y: 0, width: 16, height: 16)
        marker.cornerRadius = 8
        marker.backgroundColor = UIColor(Palette.working).cgColor
        marker.borderColor = UIColor.white.cgColor
        marker.borderWidth = 2
        for mark in [route, marker] {
            mark.opacity = 0
            scene.addSublayer(mark)
        }
    }

    /// Shows where Claude pointed (0..1 across the picture), and the way there from `from`.
    func point(at: CGPoint, from: CGPoint?) {
        guard pictureSize.width > 0, pictureSize.height > 0 else { return }
        let shown = AVMakeRect(aspectRatio: pictureSize, insideRect: scene.bounds)
        func place(_ p: CGPoint) -> CGPoint { CGPoint(x: shown.minX + p.x * shown.width, y: shown.minY + p.y * shown.height) }
        let path = UIBezierPath()
        if let from {
            path.move(to: place(from))
            path.addLine(to: place(at))
        }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        marker.position = place(at)
        route.path = path.cgPath
        CATransaction.commit()
        let fade = CAKeyframeAnimation(keyPath: "opacity")
        fade.values = [1, 1, 0]
        fade.keyTimes = [0, 0.75, 1]
        fade.duration = 3
        for mark in [route, marker] { mark.add(fade, forKey: "fade") }
    }

    private func hideMarker() {
        for mark in [route, marker] { mark.removeAnimation(forKey: "fade") }
    }

    required init?(coder: NSCoder) { fatalError("not from a nib") }

    override func layoutSubviews() {
        super.layoutSubviews()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        if scene.bounds.size != bounds.size { hideMarker() }
        // Not `frame`, which would undo a transform.
        scene.bounds = bounds
        scene.position = CGPoint(x: bounds.midX, y: bounds.midY)
        pictures.frame = scene.bounds
        CATransaction.commit()
        let scale = window?.screen.nativeScale ?? traitCollection.displayScale
        onSize?(CGSize(width: bounds.width * scale, height: bounds.height * scale))
    }
}

final class PictureSink: @unchecked Sendable {
    private let renderer: AVSampleBufferVideoRenderer
    private var format: CMVideoFormatDescription?

    init(_ renderer: AVSampleBufferVideoRenderer) { self.renderer = renderer }

    /// Shows a picture at the screen's next refresh. One thread at a time.
    func show(_ picture: CVPixelBuffer) {
        if format == nil || !CMVideoFormatDescriptionMatchesImageBuffer(format!, imageBuffer: picture) {
            format = nil
            CMVideoFormatDescriptionCreateForImageBuffer(allocator: nil, imageBuffer: picture, formatDescriptionOut: &format)
        }
        guard let format else { return }
        var timing = CMSampleTimingInfo(duration: .invalid, presentationTimeStamp: CMClockGetTime(CMClockGetHostTimeClock()), decodeTimeStamp: .invalid)
        var sample: CMSampleBuffer?
        CMSampleBufferCreateReadyWithImageBuffer(allocator: nil, imageBuffer: picture, formatDescription: format, sampleTiming: &timing, sampleBufferOut: &sample)
        guard let sample else { return }
        // Not queued for its time: the newest picture is always the one to see.
        if let all = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: true) as? [NSMutableDictionary] {
            all.first?[kCMSampleAttachmentKey_DisplayImmediately] = true
        }
        // The system takes the renderer's decoder away in the background, for one.
        if renderer.status == .failed || renderer.requiresFlushToResumeDecoding { renderer.flush() }
        renderer.enqueue(sample)
    }

    /// Black again, so one computer's last picture isn't seen under another's name.
    func clear() {
        renderer.flush(removingDisplayedImage: true)
    }
}

struct ScreenView: UIViewRepresentable {
    let view: PictureView

    func makeUIView(context: Context) -> PictureView { view }
    func updateUIView(_: PictureView, context: Context) {}
}
