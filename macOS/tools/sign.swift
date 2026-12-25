import Foundation
import CryptoKit

let args = CommandLine.arguments
guard (args.count == 4 && args[1] == "init") ||
      (args.count == 6 && ["sign","verify"].contains(args[1])) else { exit(64) }
let keyPath = URL(fileURLWithPath: args[2])
let publicPath = URL(fileURLWithPath: args[3])
if args[1] == "init" {
    let key = Curve25519.Signing.PrivateKey()
    guard !FileManager.default.fileExists(atPath: publicPath.path) else { exit(2) }
    try key.rawRepresentation.write(to: keyPath, options: .withoutOverwriting)
    try key.publicKey.rawRepresentation.base64EncodedData().write(to: publicPath, options: .withoutOverwriting)
} else {
    guard let raw = Data(base64Encoded:try Data(contentsOf:publicPath)) else { exit(3) }
    let pub = try Curve25519.Signing.PublicKey(rawRepresentation:raw)
    let file = URL(fileURLWithPath:args[4])
    let bytes = try Data(contentsOf:file)
    let digest = SHA256.hash(data:bytes).map{String(format:"%02x",$0)}.joined()
    let kind = file.pathExtension == "pkg" ? "universal-pkg" : "universal"
    let record = "io.matterflow.desktop macos \(kind) \(args[5]) \(bytes.count) \(digest)"
    let output = file.appendingPathExtension("sig")
    if args[1] == "sign" {
        let key = try Curve25519.Signing.PrivateKey(rawRepresentation: Data(contentsOf:keyPath))
        guard key.publicKey.rawRepresentation == raw else { exit(3) }
        let sig = try key.signature(for:Data(record.utf8)).base64EncodedString()
        try Data("\(record) \(sig)".utf8).write(to:output, options:.atomic)
    }
    let signed = try String(contentsOf:output,encoding:.utf8)
    guard signed.hasPrefix(record+" "),
          let signature = Data(base64Encoded:String(signed.dropFirst(record.count+1))),
          pub.isValidSignature(signature,for:Data(record.utf8)) else { exit(4) }
    print("OK",file.lastPathComponent)
}
