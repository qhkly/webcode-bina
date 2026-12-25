#!/usr/bin/env python3
"""Generic demo client for the loopback-only native-interface pilot.

No generated stubs or application-specific schema. Discover the authorized
methods and pin one version. For a cached client, retain the discovered
version and send it unchanged rather than silently negotiating a new version.
"""
import argparse
import json
import os
import sys
import urllib.error
import urllib.parse
import urllib.request


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("port", type=int)
    parser.add_argument("operation", nargs="?")
    parser.add_argument("args", nargs="*")
    opts = parser.parse_args()
    if not 1 <= opts.port <= 65535:
        parser.error("port must be between 1 and 65535")
    token = os.environ.get("BINA_QUERY_TOKEN", "")
    if len(token) != 64 or any(c not in "0123456789abcdefABCDEF" for c in token):
        parser.error("a short-term 64-character hex BINA_QUERY_TOKEN is required")
    base = f"http://127.0.0.1:{opts.port}/v1/"
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect())

    def request(path, fields=None):
        data = None if fields is None else urllib.parse.urlencode(fields).encode("ascii")
        req = urllib.request.Request(base + path, data=data, headers={"Authorization": "Bearer " + token})
        with opener.open(req, timeout=4) as response:
            raw = response.read(4097)
            if len(raw) > 4096:
                raise ValueError("response budget")
            return json.loads(raw)

    discovery = request("interface")
    if opts.operation is None:
        print(json.dumps(discovery, ensure_ascii=False))
        return
    method = next((m for m in discovery["methods"] if m["method"] == opts.operation), None)
    if method is None:
        raise ValueError("operation absent from authorized interface")
    if len(opts.args) != len(method["params"]):
        raise ValueError("wrong number of arguments for discovered signature")
    result = request("call", [("service", discovery["service"]), ("operation", method["method"]),
                              ("version", method["version"]), *(("arg", v) for v in opts.args)])
    print(json.dumps(result, ensure_ascii=False))


if __name__ == "__main__":
    try:
        main()
    except urllib.error.HTTPError as e:
        # Fixed bounded status; never print the request, raw args or credentials.
        print(f"Bina service rejected request (HTTP {e.code})", file=sys.stderr)
        sys.exit(1)
    except (urllib.error.URLError, TimeoutError, ValueError, KeyError, TypeError):
        print("Bina service unavailable or invalid response/call", file=sys.stderr)
        sys.exit(1)
