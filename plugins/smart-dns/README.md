# Smart DNS

Smart DNS uses your provider's DNS server for selected WASM plugins on Linux Stations. Goodwin connects to the returned IP addresses while preserving the original hostname and TLS verification. This changes name resolution for host HTTP and WebSocket traffic. The Station's system resolver, native plugins and Alice keep their own network settings.

1. Install `smart-dns-wasm32.tar.gz` on a Goodwin build with Smart DNS support.
2. Open **Plugins**, then **Smart DNS** → **Settings**. Enter your provider's IPv4 or IPv6 address, or its full DNS-over-HTTPS URL. Standard DNS uses port 53 over UDP and TCP. For a server on another port, use `IPv4:port` or `[IPv6]:port`. For DoH, include the provider's path, such as `https://dns.example.com/dns-query`.
3. Open **Plugins** and select **Smart DNS** in **Network route** on each package that should use it. The route covers every connection in that package. If the provider requires a registered public IP, register the Station network's public IP with the provider.

Goodwin remembers the route after restart. If Smart DNS is disabled, removed or unreachable, packages assigned to it report a network error. Choose **Direct** or another available route to restore their connections. For DoH, Goodwin uses the system resolver to find the DoH server itself and sends provider hostname lookups over HTTPS. [DNS over HTTPS](https://www.rfc-editor.org/rfc/rfc8484.html)

The panel API can check an individual hostname. Send `POST /api/plugins/smart-dns/check` with `{"hostname":"api.example.com"}` and the panel's usual authentication. The check returns an `addresses` array or a lookup error.

Build the archive with `bash scripts/build-wasm-plugins.sh --package-dir target/plugins` after installing the panel dependencies.
