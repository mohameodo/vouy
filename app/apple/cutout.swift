import AppKit
import CoreImage
import Vision

@_cdecl("vouy_cutout")
public func vouyCutout(_ from: UnsafePointer<CChar>?, _ to: UnsafePointer<CChar>?) -> Int32 {
    guard #available(macOS 14.0, *), let from, let to else { return 2 }
    return autoreleasepool {
        let handler = VNImageRequestHandler(url: URL(fileURLWithPath: String(cString: from)))
        let request = VNGenerateForegroundInstanceMaskRequest()
        guard (try? handler.perform([request])) != nil else { return 2 }
        guard let found = request.results?.first, !found.allInstances.isEmpty else { return 1 }
        guard let buffer = try? found.generateMaskedImage(ofInstances: found.allInstances, from: handler, croppedToInstancesExtent: false) else { return 2 }
        let picture = CIImage(cvPixelBuffer: buffer)
        guard let space = CGColorSpace(name: CGColorSpace.sRGB) else { return 2 }
        let done: Void? = try? CIContext().writePNGRepresentation(of: picture, to: URL(fileURLWithPath: String(cString: to)), format: .RGBA8, colorSpace: space)
        return done == nil ? 2 : 0
    }
}
