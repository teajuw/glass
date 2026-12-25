import AVFoundation
import SwiftUI

/// Where pictures go: a layer that shows each one as soon as it's given.
final class PictureView: UIView {
    private let pictures = AVSampleBufferDisplayLayer()
    /// Safe to use from the session's thread, unlike the view.
    let sink: PictureSink
    /// The size to show the picture at, in pixels.
    var onSize: ((CGSize) -> Void)?

    init() {
        sink = PictureSink(pictures.sampleBufferRenderer)
        super.init(frame: .zero)
        backgroundColor = .black
        pictures.videoGravity = .resizeAspect
        layer.addSublayer(pictures)
    }

    required init?(coder: NSCoder) { fatalError("not from a nib") }

    override func layoutSubviews() {
        super.layoutSubviews()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        pictures.frame = bounds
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
