import Darwin
import Foundation

final class SocketClient: @unchecked Sendable {
    static var socketPath: String {
        let home = ProcessInfo.processInfo.environment["HOME"] ?? "/tmp"
        return "\(home)/.config/eqx/eqx.sock"
    }

    private static func connectFd(timeoutMs: Int) -> Int32? {
        let fd = socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { return nil }
        var tv = timeval(tv_sec: timeoutMs / 1000, tv_usec: Int32((timeoutMs % 1000) * 1000))
        setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size))
        setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size))

        var addr = sockaddr_un()
        addr.sun_family = sa_family_t(AF_UNIX)
        let pathBytes = Array(socketPath.utf8CString)
        guard pathBytes.count <= MemoryLayout.size(ofValue: addr.sun_path) else {
            close(fd)
            return nil
        }
        withUnsafeMutablePointer(to: &addr.sun_path) { ptr in
            ptr.withMemoryRebound(to: CChar.self, capacity: pathBytes.count) { dst in
                for (i, b) in pathBytes.enumerated() { dst[i] = b }
            }
        }
        let len = socklen_t(MemoryLayout<sockaddr_un>.size)
        let rc = withUnsafePointer(to: &addr) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sa in
                Darwin.connect(fd, sa, len)
            }
        }
        if rc != 0 {
            close(fd)
            return nil
        }
        return fd
    }

    private static func writeAll(fd: Int32, data: Data) -> Bool {
        data.withUnsafeBytes { raw in
            guard let base = raw.baseAddress else { return false }
            var sent = 0
            while sent < data.count {
                let n = Darwin.write(fd, base.advanced(by: sent), data.count - sent)
                if n <= 0 { return false }
                sent += n
            }
            return true
        }
    }

    static func call(_ payload: [String: Any], timeoutMs: Int = 2000) -> Response? {
        guard let fd = connectFd(timeoutMs: timeoutMs) else { return nil }
        defer { close(fd) }
        guard var json = try? JSONSerialization.data(withJSONObject: payload) else { return nil }
        json.append(0x0A)
        guard writeAll(fd: fd, data: json) else { return nil }

        var buf = Data()
        var chunk = [UInt8](repeating: 0, count: 4096)
        while true {
            let n = Darwin.read(fd, &chunk, chunk.count)
            if n <= 0 { break }
            buf.append(contentsOf: chunk[0..<n])
            if buf.contains(0x0A) { break }
        }
        guard let nl = buf.firstIndex(of: 0x0A) else { return nil }
        return try? JSONDecoder().decode(Response.self, from: buf[..<nl])
    }

    /// A transient set is applied but not saved as the daemon's restart state.
    static func callSet(settings: EqSettings, transient: Bool = false) -> Response? {
        struct SetEnvelope: Encodable {
            let cmd = "set"
            let settings: EqSettings
            let transient: Bool?
        }
        guard let fd = connectFd(timeoutMs: 1500) else { return nil }
        defer { close(fd) }
        guard var json = try? JSONEncoder().encode(SetEnvelope(settings: settings, transient: transient ? true : nil)) else { return nil }
        json.append(0x0A)
        guard writeAll(fd: fd, data: json) else { return nil }

        var buf = Data()
        var chunk = [UInt8](repeating: 0, count: 4096)
        while true {
            let n = Darwin.read(fd, &chunk, chunk.count)
            if n <= 0 { break }
            buf.append(contentsOf: chunk[0..<n])
            if buf.contains(0x0A) { break }
        }
        guard let nl = buf.firstIndex(of: 0x0A) else { return nil }
        return try? JSONDecoder().decode(Response.self, from: buf[..<nl])
    }

    final class Subscription: @unchecked Sendable {
        private var cancelled = false
        private var currentFd: Int32 = -1
        private let lock = NSLock()

        func start(onStatus: @escaping @Sendable (Status?) -> Void) {
            DispatchQueue.global(qos: .utility).async { [weak self] in
                while let self, !self.isCancelled {
                    if let fd = SocketClient.connectFd(timeoutMs: 1000) {
                        self.setFd(fd)
                        let sub = Data("{\"cmd\":\"subscribe\"}\n".utf8)
                        if SocketClient.writeAll(fd: fd, data: sub) {
                            var buf = Data()
                            var chunk = [UInt8](repeating: 0, count: 4096)
                            let decoder = JSONDecoder()
                            while !self.isCancelled {
                                let n = Darwin.read(fd, &chunk, chunk.count)
                                if n == 0 { break }
                                if n < 0 {
                                    if errno == EAGAIN || errno == EWOULDBLOCK { continue }
                                    break
                                }
                                buf.append(contentsOf: chunk[0..<n])
                                while let nl = buf.firstIndex(of: 0x0A) {
                                    let line = buf.subdata(in: 0..<nl)
                                    buf.removeSubrange(0...nl)
                                    if let st = try? decoder.decode(Status.self, from: line) {
                                        onStatus(st)
                                    }
                                }
                            }
                        }
                        self.setFd(-1)
                        close(fd)
                    }
                    onStatus(nil)
                    if !self.isCancelled {
                        Thread.sleep(forTimeInterval: 0.5)
                    }
                }
            }
        }

        private var isCancelled: Bool {
            lock.lock(); defer { lock.unlock() }
            return cancelled
        }

        private func setFd(_ fd: Int32) {
            lock.lock(); defer { lock.unlock() }
            currentFd = fd
        }

        func stop() {
            lock.lock()
            cancelled = true
            let fd = currentFd
            lock.unlock()
            if fd >= 0 { Darwin.shutdown(fd, SHUT_RDWR) }
        }
    }
}
