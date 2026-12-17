import Foundation
import Network

/// macOS 原生 Bonjour mDNS 发现 + 相机热点网关探测
@MainActor
final class BonjourCameraBrowser {
    private var ptpBrowser: NWBrowser?
    private var nikonBrowser: NWBrowser?
    private var onUpdate: (([DiscoveredCamera]) -> Void)?
    private var discoveredByKey: [String: DiscoveredCamera] = [:]

    func start(onUpdate: @escaping @Sendable ([DiscoveredCamera]) -> Void) {
        stop()
        self.onUpdate = onUpdate

        let params = NWParameters()
        params.includePeerToPeer = true

        ptpBrowser = makeBrowser(type: "_ptp._tcp", params: params)
        nikonBrowser = makeBrowser(type: "_nikon._tcp", params: params)

        ptpBrowser?.start(queue: .main)
        nikonBrowser?.start(queue: .main)
    }

    func stop() {
        ptpBrowser?.cancel()
        nikonBrowser?.cancel()
        ptpBrowser = nil
        nikonBrowser = nil
    }

    private func makeBrowser(type: String, params: NWParameters) -> NWBrowser {
        let browser = NWBrowser(for: .bonjour(type: type, domain: nil), using: params)
        browser.browseResultsChangedHandler = { [weak self] results, _ in
            Task { @MainActor in
                self?.handleResults(results)
            }
        }
        return browser
    }

    private func handleResults(_ results: Set<NWBrowser.Result>) {
        for result in results {
            guard case let .service(name, type, domain, _) = result.endpoint else {
                continue
            }

            var txtDict: [String: String] = [:]
            if case let .bonjour(txtRecord) = result.metadata {
                for key in ["apps", "guid", "vid", "pid", "seq", "ver"] {
                    if let val = txtRecord.dictionary[key] {
                        txtDict[key] = val
                    }
                }
            }

            let apps = (txtDict["apps"] ?? "").uppercased()
            let mode: CameraMode = if apps.contains("PAIR") || apps.contains("NSPP") {
                .pairing
            } else if apps.contains("NSCC") {
                .transfer
            } else {
                .unknown
            }

            resolveEndpoint(name: name, type: type, domain: domain) { [weak self] host, port in
                Task { @MainActor in
                    guard let self else { return }
                    let cam = DiscoveredCamera(
                        name: name,
                        host: host,
                        port: port,
                        guid: txtDict["guid"],
                        mode: mode,
                        isApFallback: false
                    )
                    self.discoveredByKey[cam.id] = cam
                    self.onUpdate?(Array(self.discoveredByKey.values))
                }
            }
        }
    }

    /// 通过 NWConnection 临时解析 Bonjour 服务的实际 IPv4 地址
    private func resolveEndpoint(
        name: String,
        type: String,
        domain: String,
        completion: @escaping @Sendable (String, UInt16) -> Void
    ) {
        let endpoint = NWEndpoint.service(name: name, type: type, domain: domain, interface: nil)
        let conn = NWConnection(to: endpoint, using: .tcp)
        conn.stateUpdateHandler = { state in
            switch state {
            case .ready:
                if let remote = conn.currentPath?.remoteEndpoint,
                   case let .hostPort(host, port) = remote
                {
                    let hostStr = Self.cleanHostString("\(host)")
                    completion(hostStr, port.rawValue)
                }
                conn.cancel()
            case .failed, .cancelled:
                conn.cancel()
            default:
                break
            }
        }
        conn.start(queue: .global(qos: .userInitiated))
    }

    private nonisolated static func cleanHostString(_ raw: String) -> String {
        if let pct = raw.firstIndex(of: "%") {
            return String(raw[..<pct])
        }
        return raw
    }
}
