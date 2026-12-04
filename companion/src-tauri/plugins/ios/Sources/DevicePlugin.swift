import Darwin
import Foundation
import Tauri

private struct DiscoveryArgs: Decodable {
    let speakerId: String?
}

final class DevicePlugin: Plugin {
    private var search: SpeakerSearch?

    @objc func legacyProfiles(_ invoke: Invoke) {
        invoke.resolve(["profiles": UserDefaults.standard.string(forKey: "goodwin.profiles.v1")])
    }

    @objc func discover(_ invoke: Invoke) {
        guard let args = try? invoke.parseArgs(DiscoveryArgs.self) else {
            invoke.reject("Invalid discovery arguments")
            return
        }
        DispatchQueue.main.async {
            guard self.search == nil else { invoke.reject("Discovery already running"); return }
            let search = SpeakerSearch(speakerId: args.speakerId) { speakers, error in
                self.search = nil
                if let error = error { invoke.reject(error) }
                else { invoke.resolve(["speakers": speakers]) }
            }
            self.search = search
            search.start()
        }
    }
}

private final class SpeakerSearch: NSObject, NetServiceBrowserDelegate, NetServiceDelegate {
    private let browser = NetServiceBrowser()
    private let speakerId: String?
    private var services: [String: NetService] = [:]
    private var speakers: [String: [String: Any]] = [:]
    private var complete: (([[String: Any]], String?) -> Void)?

    init(speakerId: String?, complete: @escaping ([[String: Any]], String?) -> Void) {
        self.speakerId = speakerId
        self.complete = complete
    }

    func start() {
        browser.delegate = self
        browser.searchForServices(ofType: "_goodwin._tcp.", inDomain: "local.")
        DispatchQueue.main.asyncAfter(deadline: .now() + 4) { [weak self] in self?.finish(nil) }
    }

    func netServiceBrowser(_ browser: NetServiceBrowser, didFind service: NetService, moreComing: Bool) {
        services[service.name] = service
        service.delegate = self
        service.resolve(withTimeout: 3)
    }

    func netServiceBrowser(_ browser: NetServiceBrowser, didRemove service: NetService, moreComing: Bool) {
        services.removeValue(forKey: service.name)?.stop()
        speakers.removeValue(forKey: service.name)
    }

    func netServiceBrowser(_ browser: NetServiceBrowser, didNotSearch errorDict: [String: NSNumber]) {
        finish("Discovery failed")
    }

    func netServiceDidResolveAddress(_ service: NetService) {
        guard services[service.name] === service, let txt = service.txtRecordData(),
              let bytes = NetService.dictionary(fromTXTRecord: txt)["id"],
              let id = String(data: bytes, encoding: .ascii), id.count == 32,
              id.allSatisfy({ "0123456789abcdef".contains($0) }),
              speakerId == nil || id == speakerId,
              (1...65535).contains(service.port) else { return }
        let addresses = (service.addresses ?? []).compactMap { data -> String? in
            data.withUnsafeBytes { bytes in
                guard let address = bytes.bindMemory(to: sockaddr.self).baseAddress else { return nil }
                var buffer = [CChar](repeating: 0, count: Int(NI_MAXHOST))
                guard getnameinfo(address, socklen_t(data.count), &buffer, socklen_t(buffer.count),
                                  nil, 0, NI_NUMERICHOST) == 0 else { return nil }
                let ip = String(cString: buffer)
                return ip.contains("%") ? nil : ip
            }
        }
        speakers[service.name] = ["id": id, "name": service.name, "addresses": addresses,
                                  "panelUrl": "http://goodwin-\(id).local:\(service.port)/"]
        if speakerId != nil && addresses.contains(where: { !$0.lowercased().hasPrefix("fe80:") }) {
            finish(nil)
        }
    }

    private func finish(_ error: String?) {
        guard let callback = complete else { return }
        complete = nil
        browser.stop()
        services.values.forEach { $0.stop() }
        callback(Array(speakers.values), error)
    }
}

@_cdecl("init_plugin_device")
public func initPlugin() -> Plugin { DevicePlugin() }
