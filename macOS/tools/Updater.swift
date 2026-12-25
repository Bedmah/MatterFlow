import AppKit
import CryptoKit

private let fm = FileManager.default
private let identifier = "io.matterflow.desktop"
private let parent = getppid()
enum Failure: Error { case invalid, busy, space, denied, install }

func check(_ condition: Bool) throws {
    if !condition { throw Failure.invalid }
}
func run(_ program: String, _ args: [String]) throws {
    let task = Process()
    task.executableURL = URL(fileURLWithPath: program)
    task.arguments = args
    task.standardOutput = FileHandle.nullDevice
    task.standardError = FileHandle.nullDevice
    try task.run()
    task.waitUntilExit()
    try check(task.terminationStatus == 0)
}
func version(_ app: URL) throws -> String {
    let plist = app.appendingPathComponent("Contents/Info.plist")
    guard let info = try PropertyListSerialization.propertyList(from: Data(contentsOf:plist), format:nil) as? [String:Any],
          info["CFBundleIdentifier"] as? String == identifier,
          info["CFBundleExecutable"] as? String == "MatterFlow",
          info["CFBundlePackageType"] as? String == "APPL",
          let minimum = info["LSMinimumSystemVersion"] as? String,
          let v = info["CFBundleShortVersionString"] as? String else { throw Failure.invalid }
    let os = ProcessInfo.processInfo.operatingSystemVersion
    let current = "\(os.majorVersion).\(os.minorVersion).\(os.patchVersion)"
    try check(minimum.compare(current,options:.numeric) != .orderedDescending)
    // Bundle.executableArchitectures can omit translated slices. Check the actual fat Mach-O.
    let f = try FileHandle(forReadingFrom: app.appendingPathComponent("Contents/MacOS/MatterFlow"))
    defer { try? f.close() }
    let h = [UInt8](try f.read(upToCount:48) ?? Data())
    try check(h.count==48)
    func field(_ i:Int)->UInt32 { h[i..<(i+4)].reduce(0){($0<<8)|UInt32($1)} }
    try check(field(0)==0xcafebabe && field(4)==2)
    try check(Set([field(8),field(28)])==Set([UInt32(CPU_TYPE_ARM64),UInt32(CPU_TYPE_X86_64)]))
    return v
}
enum Launch { case ready, failed, uncertain }

func running(_ url: URL) -> Bool {
    NSRunningApplication.runningApplications(withBundleIdentifier: identifier).contains {
        !$0.isTerminated && $0.bundleURL?.resolvingSymlinksInPath().path == url.path
    }
}

func launch(_ url: URL, transaction: String, receipt: URL, expected: String) -> Launch {
    let config = NSWorkspace.OpenConfiguration()
    config.arguments = ["--updated", transaction]
    var result: NSRunningApplication?
    var done = false
    NSWorkspace.shared.openApplication(at:url, configuration:config) { app, _ in
        DispatchQueue.main.async { result = app; done = true }
    }
    // A consent dialog is not a failure. Never swap under a live or unresolved launch.
    let deadline = ProcessInfo.processInfo.systemUptime + 180
    while ProcessInfo.processInfo.systemUptime < deadline {
        RunLoop.current.run(until: Date().addingTimeInterval(0.2))
        if !done { continue }
        guard let app = result else { return .failed }
        if app.isTerminated { return .failed }
        guard app.bundleURL?.resolvingSymlinksInPath().path == url.path else { return .uncertain }
        if (try? String(contentsOf:receipt,encoding:.utf8)) == "\(app.processIdentifier) \(expected)" {
            RunLoop.current.run(until: Date().addingTimeInterval(1))
            return app.isTerminated ? .failed : .ready
        }
    }
    return .uncertain
}

func restartOld(_ app: URL) {
    if !running(app) { try? run("/usr/bin/open",[app.path]) }
}
func update() throws {
    let args = CommandLine.arguments
    try check(args.count == 4 && ["verify","install","verify-pkg","install-pkg"].contains(args[1]))
    let app = URL(fileURLWithPath:args[0]).resolvingSymlinksInPath()
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    let old = try version(app)
    let v = args[3]
    try check(v.range(of: #"^[0-9]+\.[0-9]+\.[0-9]+$"#,options:.regularExpression) != nil)
    try check(v.compare(old,options:.numeric) == .orderedDescending)
    let source = URL(fileURLWithPath:args[2])
    let key = try Data(contentsOf:app.appendingPathComponent("Contents/Resources/update.pub"))
    guard let raw = Data(base64Encoded:key) else { throw Failure.invalid }
    let pub = try Curve25519.Signing.PublicKey(rawRepresentation:raw)
    let record = try String(contentsOf:source.appendingPathComponent("update.sig"),encoding:.utf8)
    let pkg = args[1].hasSuffix("-pkg")
    let input = source.appendingPathComponent(pkg ? "update.pkg" : "update.zip")
    let bytes = try Data(contentsOf:input)
    let digest = SHA256.hash(data:bytes).map{String(format:"%02x",$0)}.joined()
    let kind = pkg ? "universal-pkg" : "universal"
    let message = "\(identifier) macos \(kind) \(v) \(bytes.count) \(digest)"
    guard record.hasPrefix(message+" "), let signature = Data(base64Encoded:String(record.dropFirst(message.count+1))),
          pub.isValidSignature(signature,for:Data(message.utf8)) else { throw Failure.invalid }
    let folder = app.deletingLastPathComponent()
    if pkg {
        if args[1] == "install-pkg" { try check(app.path == "/Applications/MatterFlow.app") }
    } else if !fm.isWritableFile(atPath:folder.path) || !fm.isWritableFile(atPath:app.path) {
        throw Failure.denied
    }
    let space = try folder.resourceValues(forKeys:[.volumeAvailableCapacityKey]).volumeAvailableCapacity ?? 0
    guard space > bytes.count*5 + 64*1024*1024 else { throw Failure.space }
    if args[1].hasPrefix("verify") { return }
    let fd = Darwin.open(app.path,O_RDONLY)
    guard fd >= 0 && flock(fd,LOCK_EX|LOCK_NB)==0 else { throw Failure.busy }
    defer { close(fd) }
    let transaction = UUID().uuidString
    let staging = (pkg ? fm.temporaryDirectory : folder).appendingPathComponent(".MatterFlow-"+transaction)
    try fm.createDirectory(at:staging,withIntermediateDirectories:false,attributes:[.posixPermissions:0o700])
    var preserve = false
    defer { if !preserve { try? fm.removeItem(at:staging) } }
    if pkg {
        let installer = staging.appendingPathComponent("MatterFlow-\(v).pkg")
        try fm.copyItem(at:input,to:installer)
        try check(try Data(contentsOf:installer) == bytes)
        try run("/usr/sbin/pkgutil",["--payload-files",installer.path])
        try commit()
        guard !running(app) else { throw Failure.busy }
        try run("/usr/bin/open",["-W","-n","-b","com.apple.installer",installer.path])
        return
    }
    let archive = staging.appendingPathComponent("update.zip")
    try fm.copyItem(at:source.appendingPathComponent("update.zip"),to:archive)
    try check(try Data(contentsOf:archive) == bytes)
    try run("/usr/bin/ditto",["-x","-k",archive.path,staging.path])
    let next = staging.appendingPathComponent("MatterFlow.app")
    try check(try version(next) == v)
    try check(try Data(contentsOf:next.appendingPathComponent("Contents/Resources/update.pub")) == key)
    try run("/usr/bin/codesign",["--verify","--strict","--all-architectures",next.path])
    try fm.removeItem(at:archive)
    try commit()
    guard !running(app) else { throw Failure.busy }
    if (try? version(app)) != old || renamex_np(app.path,next.path,UInt32(RENAME_SWAP)) != 0 {
        restartOld(app)
        throw Failure.install
    }
    let receipt = staging.appendingPathComponent("ready")
    switch launch(app, transaction:transaction, receipt:receipt, expected:v) {
    case .ready: return
    case .uncertain:
        preserve = true
    case .failed:
        if !running(app), (try? version(app)) == v,
           renamex_np(app.path,next.path,UInt32(RENAME_SWAP)) == 0 {
            restartOld(app)
        } else { preserve = true }
    }
    throw Failure.install
}
func commit() throws {
    FileHandle.standardOutput.write(Data("READY\n".utf8))
    guard readLine()=="COMMIT" else { throw Failure.busy }
    for _ in 0..<300 {
        if kill(parent,0) != 0 { break }
        usleep(100000)
    }
    guard kill(parent,0) != 0 else { throw Failure.busy }
}
do { try update() }
catch Failure.space { exit(4) }
catch Failure.denied { exit(5) }
catch { exit(1) }
