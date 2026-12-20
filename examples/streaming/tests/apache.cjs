const { spawn } = require("node:child_process");
const { once } = require("node:events");
const { writeFileSync } = require("node:fs");
const { join } = require("node:path");
const http = require("node:http");

async function listen(server) {
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  return server.address().port;
}

async function apache(dir, origin, root) {
  // Ask the OS for an unused loopback port. The child only serves this proxy.
  const probe = http.createServer();
  const port = await listen(probe);
  await new Promise(resolve => probe.close(resolve));
  const modules = process.env.HTTPD_MODULES || "/usr/libexec/apache2";
  const config = join(dir, "httpd.conf");
  writeFileSync(config, `ServerRoot "${dir}"
DefaultRuntimeDir "${dir}"
ServerName localhost
Listen 127.0.0.1:${port}
PidFile "${dir}/httpd.pid"
ErrorLog /dev/stderr
LoadModule mpm_event_module "${modules}/mod_mpm_event.so"
<IfModule !unixd_module>
LoadModule unixd_module "${modules}/mod_unixd.so"
</IfModule>
LoadModule authz_core_module "${modules}/mod_authz_core.so"
LoadModule proxy_module "${modules}/mod_proxy.so"
LoadModule proxy_http_module "${modules}/mod_proxy_http.so"
ProxyRequests Off
ProxyPreserveHost On
${root ? `DocumentRoot "${root}"
<Directory "${root}">
  Require all granted
</Directory>
<FilesMatch "[.]js$">
  ForceType text/javascript
</FilesMatch>
<FilesMatch "[.]html$">
  ForceType text/html
</FilesMatch>` : `ProxyPass "/" "${origin}/"`}
`);
  const child = spawn(process.env.HTTPD || "/usr/sbin/httpd", ["-X", "-f", config], { stdio: "inherit" });
  const url = "http://127.0.0.1:" + port;
  try {
    for (let i = 0; i < 100 && child.exitCode === null; i++) {
      try {
        const probe = await fetch(url + "/probe");
        await probe.text();
        return { url, child };
      } catch { await new Promise(resolve => setTimeout(resolve, 30)); }
    }
    throw Error("Could not start local Apache");
  } catch (error) { child.kill(); throw error; }
}

module.exports = { apache, listen };
