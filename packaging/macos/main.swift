// The sandboxed menu item is a client. Quitting never stops the boot service.
import AppKit
import Darwin
import Security

private let checking = CommandLine.arguments.dropFirst().first == "--check-install"
#if HOMEBREW
private let endpoint = "http://127.0.0.1:8790/"
private let support = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support")
private let legacyHome = support.appendingPathComponent("Hearth Homebrew")
private let home = FileManager.default.fileExists(atPath: legacyHome.path)
    ? legacyHome : support.appendingPathComponent("Sketos Homebrew")
private func serverRunning() -> Bool {
    guard let pid = try? String(contentsOf: home.appendingPathComponent("service.pid"), encoding: .ascii)
        .trimmingCharacters(in: .whitespacesAndNewlines), Int32(pid) != nil else { return false }
    let check = Process()
    check.executableURL = URL(fileURLWithPath: "/usr/sbin/lsof")
    check.arguments = ["-nP","-a","-p",pid,"-c","hearth-server","-iTCP@127.0.0.1:8790","-sTCP:LISTEN","-t"]
    check.standardOutput = FileHandle.nullDevice
    check.standardError = FileHandle.nullDevice
    do { try check.run() } catch { return false }
    check.waitUntilExit()
    return check.terminationStatus == 0
}
private func setupCode() -> String? {
    let path = home.appendingPathComponent("core/setup-link")
    guard let value = try? String(contentsOf: path, encoding: .ascii),
          value.hasPrefix(endpoint + "#") else { return nil }
    let token = value.dropFirst(endpoint.count + 1).trimmingCharacters(in: .newlines)
    guard token.count == 43, token.allSatisfy({ $0.isLetter || $0.isNumber || $0 == "-" || $0 == "_" }) else { return nil }
    return token
}
private func serverName() -> String? { "Sketos Homebrew" }
#else
private let endpoint = "http://127.0.0.1:8787/"
private let enrollment = "/Library/Application Support/Hearth/Console/enroll"


private func setupCode() -> String? {
    // This is a code, never a URL. Do not log, cache or pass it in argv.
    let fd = Darwin.open(enrollment, O_RDONLY | O_NOFOLLOW | O_NONBLOCK)
    guard fd >= 0 else { return nil }
    let input = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
    guard let data = try? input.read(upToCount: 44), data.count == 43,
          let value = String(data: data, encoding: .ascii),
          value.allSatisfy({ $0.isLetter || $0.isNumber || $0 == "-" || $0 == "_" })
    else { return nil }
    return value
}

private func serverName() -> String? {
    let fd = Darwin.open("/Library/Application Support/Hearth/Console/name", O_RDONLY | O_NOFOLLOW | O_NONBLOCK)
    guard fd >= 0 else { return nil }
    let input = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
    guard let data = try? input.read(upToCount: 65), (1...64).contains(data.count),
          let name = String(data: data, encoding: .utf8),
          name.rangeOfCharacter(from: .controlCharacters) == nil else { return nil }
    return name
}

#endif
private let appVersion = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""

#if HOMEBREW
private let installedVersion = Bundle.main.object(forInfoDictionaryKey: "SketosFormulaVersion") as? String ?? "Unknown"
private enum Channel: String, CaseIterable {
    case stable = "Stable", dev = "Dev"
    var formula: String { self == .dev ? "sketos-dev" : "sketos" }
    var tag: String { formula + "-v" }
    static var installed: Channel { installedVersion.contains("-dev.") ? .dev : .stable }
    var command: String {
        let target = "sketosnet/tap/" + formula
        let install = self == Channel.installed ? "brew upgrade \(target)" :
            "brew install \(target) && brew upgrade \(target)"
        return "brew update && \(install) && brew services stop \(Channel.installed.formula) && \(formula) setup"
    }
}

// Release tags in the tap mirror published formula versions. Only compare
// the version text. Never execute commands or open URLs from the response.
private func latestVersion(_ refs: String, channel: Channel) -> String? {
    let prefix = "refs/tags/" + channel.tag
    return refs.split(separator: "\n").compactMap { line -> String? in
        let fields = line.split(separator: "\t")
        guard fields.count == 2, fields[1].hasPrefix(prefix) else { return nil }
        let value = String(fields[1].dropFirst(prefix.count))
        guard value.contains("-dev.") == (channel == .dev) else { return nil }
        guard value.range(of: #"^[0-9]+\.[0-9]+\.[0-9]+(-(dev|preview)\.[0-9]+)?$"#, options: .regularExpression) != nil else { return nil }
        return value
    }.max(by: older)
}

private func older(_ first: String, _ second: String) -> Bool {
    let a = first.components(separatedBy: "-")
    let b = second.components(separatedBy: "-")
    if a[0] != b[0] { return a[0].compare(b[0], options: .numeric) == .orderedAscending }
    if a.count == 1 { return false }
    return b.count == 1 || a[1].compare(b[1], options: .numeric) == .orderedAscending
}

private func checkTap(_ channel: Channel) -> String? {
    let task = Process()
    task.executableURL = URL(fileURLWithPath: "/usr/bin/git")
    task.arguments = ["ls-remote", "--tags", "--refs", "https://github.com/sketosnet/homebrew-tap.git", channel.tag + "*"]
    var env = ProcessInfo.processInfo.environment
    env["PATH"] = "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
    env["GIT_TERMINAL_PROMPT"] = "0"
    env["GIT_ASKPASS"] = "/usr/bin/false"
    env["GH_PROMPT_DISABLED"] = "1"
    task.environment = env
    task.currentDirectoryURL = FileManager.default.homeDirectoryForCurrentUser
    let pipe = Pipe()
    task.standardOutput = pipe
    task.standardError = FileHandle.nullDevice
    task.standardInput = FileHandle.nullDevice
    do { try task.run() } catch { return nil }
    DispatchQueue.global().asyncAfter(deadline: .now() + 25) {
        if task.isRunning { task.terminate() }
    }
    let data = pipe.fileHandleForReading.readDataToEndOfFile()
    task.waitUntilExit()
    guard task.terminationStatus == 0, let text = String(data: data, encoding: .utf8) else { return nil }
    return latestVersion(text, channel: channel)
}
#endif

private final class Launcher: NSObject, NSApplicationDelegate, NSMenuDelegate {
    private let title = NSMenuItem(title: "Sketos", action: nil, keyEquivalent: "")
    func menuNeedsUpdate(_ menu: NSMenu) {
        title.title = (serverName() ?? "Sketos") + "  ·  Server on this Mac"
    }
    #if HOMEBREW
    private let updateStatus = NSMenuItem(title: "Checking for updates…", action: nil, keyEquivalent: "")
    private let copyUpdate = NSMenuItem(title: "Copy Upgrade Command", action: #selector(copyCommand), keyEquivalent: "")
    private var channel = UserDefaults.standard.string(forKey: "releaseChannel").flatMap(Channel.init(rawValue:)) ?? Channel.installed
    private let channels = NSMenu()
    private var fetching = false
    @objc private func selectChannel(_ sender: NSMenuItem) {
        guard let next = Channel(rawValue: sender.title), next != channel else { return }
        channel = next
        UserDefaults.standard.set(next.rawValue, forKey: "releaseChannel")
        for entry in channels.items { entry.state = entry === sender ? .on : .off }
        copyUpdate.isHidden = true
        item?.button?.title = ""
        checkUpdates()
    }
    @objc private func checkUpdates() {
        guard !fetching else { return }
        fetching = true
        let requested = channel
        updateStatus.title = "Checking for updates…"
        DispatchQueue.global(qos: .utility).async {
            let latest = checkTap(requested)
            DispatchQueue.main.async {
                self.fetching = false
                guard requested == self.channel else { self.checkUpdates(); return }
                guard let latest = latest else {
                    self.updateStatus.title = "Check failed · Check GitHub access or network"
                    return
                }
                let switching = requested != Channel.installed
                let available = switching || older(installedVersion, latest)
                self.updateStatus.title = requested.rawValue + " · " + latest + (available ? " available" : " · up to date")
                self.copyUpdate.title = switching ? "Copy Command to Switch to " + requested.rawValue : "Copy Upgrade Command"
                self.copyUpdate.isHidden = !available
                self.item?.button?.title = available ? " ↑" : ""
                self.item?.button?.toolTip = available ? "Sketos " + latest + " available" : "Sketos " + installedVersion
            }
        }
    }
    @objc private func copyCommand() {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(channel.command, forType: .string)
        let alert = NSAlert()
        alert.messageText = "Upgrade command copied"
        alert.informativeText = "Finish imports and back up your library first. Quit the menu app, then paste the command in Terminal. Upgrading stops the server until setup runs again."
        alert.addButton(withTitle: "Keep Open")
        alert.addButton(withTitle: "Quit Menu App")
        if alert.runModal() == .alertSecondButtonReturn { quit() }
    }
    #endif
    private var item: NSStatusItem?
    func applicationDidFinishLaunching(_ notification: Notification) {
        #if !HOMEBREW
        guard let task = SecTaskCreateFromSelf(nil),
              SecTaskCopyValueForEntitlement(task, "com.apple.security.app-sandbox" as CFString, nil) as? Bool == true
        else { fail("Missing sandbox entitlement. Reinstall a verified package."); return }

        if checking {
            // Only a disposable VM supplies this writable fixture. Never write
            // or truncate, even if access is unexpectedly granted.
            let args = CommandLine.arguments
            guard args.count == 4, args[2].hasSuffix("/Sketos-guard.fixture") else { exit(1) }
            let fd = Darwin.open(args[2], O_WRONLY | O_NOFOLLOW | O_NONBLOCK)
            if fd >= 0 { Darwin.close(fd); fail("Outside fixture was writable"); return }
            guard errno == EPERM || errno == EACCES else { fail("Expected permission denial"); return }
            guard (setupCode() != nil) == (args[3] == "setup") else {
                fail("Unexpected enrollment state")
                return
            }
            if args[3] == "login" && serverName() != "VM" {
                fail("Expected the installed server name")
                return
            }
            print("Verified sandbox denial, menu label and console enrollment state")
            exit(0)
        }

        #endif
        let menu = NSMenu()
        menu.delegate = self
        menu.addItem(title)
        menu.addItem(withTitle: endpoint, action: nil, keyEquivalent: "")
        menu.addItem(withTitle: "Copy Local Address", action: #selector(copyAddress), keyEquivalent: "")
        #if HOMEBREW
        menu.addItem(withTitle: "Sketos " + installedVersion, action: nil, keyEquivalent: "")
        let selector = menu.addItem(withTitle: "Release Channel", action: nil, keyEquivalent: "")
        selector.submenu = channels
        for choice in Channel.allCases {
            let entry = channels.addItem(withTitle: choice.rawValue, action: #selector(selectChannel(_:)), keyEquivalent: "")
            entry.target = self
            entry.state = choice == channel ? .on : .off
        }
        menu.addItem(updateStatus)
        menu.addItem(withTitle: "Check for Updates…", action: #selector(checkUpdates), keyEquivalent: "")
        copyUpdate.isHidden = true
        menu.addItem(copyUpdate)
        #else
        menu.addItem(withTitle: "Sketos " + appVersion, action: nil, keyEquivalent: "")
        #endif
        menu.addItem(.separator())
        menu.addItem(withTitle: "Open Sketos", action: #selector(openConsole), keyEquivalent: "o")
        menu.addItem(withTitle: "Home Network…", action: #selector(network), keyEquivalent: "")
        menu.addItem(.separator())
        menu.addItem(withTitle: "Quit Menu Bar App", action: #selector(quit), keyEquivalent: "q")
        for entry in menu.items where entry.action != nil { entry.target = self }

        let button = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        button.button?.image = NSImage(systemSymbolName: "flame.fill", accessibilityDescription: "Sketos")
        button.button?.toolTip = "Sketos Core"
        button.menu = menu
        item = button
        #if HOMEBREW
        checkUpdates()
        Timer.scheduledTimer(withTimeInterval: 6 * 3600, repeats: true) { [weak self] _ in self?.checkUpdates() }
        #endif
        openConsole()
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        openConsole()
        return true
    }

    @objc private func openConsole() {
        #if HOMEBREW
        guard serverRunning() else { fail("Run sketos setup in Terminal to start this server."); return }
        #endif
        let link = endpoint + (setupCode().map { "#" + $0 } ?? "")
        if let url = URL(string: link), NSWorkspace.shared.open(url) { return }
        fail("Choose a default web browser and open Sketos again.")
    }

    @objc private func copyAddress() {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(endpoint, forType: .string)
    }

    @objc private func network() {
        #if HOMEBREW
        guard serverRunning() else { fail("Run sketos setup in Terminal to start this server."); return }
        #endif
        if setupCode() != nil { openConsole(); return }
        NSWorkspace.shared.open(URL(string: endpoint + "admin/remote-access")!)
    }

    @objc private func quit() { NSApp.terminate(nil) }

    private func fail(_ message: String) {
        if checking { fputs(message + "\n", stderr); exit(1) }
        let alert = NSAlert()
        alert.messageText = "Sketos Core"
        alert.informativeText = message
        NSApp.activate(ignoringOtherApps: true)
        alert.runModal()
        quit()
    }
}

#if HOMEBREW
if CommandLine.arguments.contains("--test-channels") {
    let refs = "a\trefs/tags/sketos-v0.9.0-preview.4\nb\trefs/tags/sketos-dev-v0.9.0-dev.12\nc\trefs/tags/sketos-v9.0.0;bad\nd\trefs/tags/sketos-dev-v0.9.0-dev.2"
    precondition(latestVersion(refs, channel: .stable) == "0.9.0-preview.4")
    precondition(latestVersion(refs, channel: .dev) == "0.9.0-dev.12")
    precondition(Channel.dev.command.contains("sketos-dev setup"))
    precondition(Channel.stable.command.contains("sketos setup"))
    exit(0)
}
if CommandLine.arguments.dropFirst().first == "--check-updates" {
    guard let latest = checkTap(CommandLine.arguments.contains("--dev") ? .dev : .stable) else { exit(1) }
    print("Installed \(installedVersion), latest \(latest)")
    exit(0)
}
#endif
private let app = NSApplication.shared
private let launcher = Launcher()
app.delegate = launcher
app.setActivationPolicy(.accessory)
app.run()
