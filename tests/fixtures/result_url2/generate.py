import base64
import copy
import hashlib
import hmac
import json
import subprocess
import tempfile
from pathlib import Path


def openssl(*args, data=None):
    return subprocess.run(
        ["openssl", *map(str, args)], input=data, capture_output=True, check=True
    ).stdout


def encoded(data):
    return base64.urlsafe_b64encode(data).rstrip(b"=")


def compact(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode()


def generate():
    destination = Path(__file__).parent
    payload = {
        "header": {
            "type": "PaymentStateNotification",
            "version": "1.0.0",
            "timestamp": "1691186412",
        },
        "data": {
            "shop": "my-shop",
            "opKey": "14D2B521-4EAB-492A-9D91-00D12FF24D57-1NvHQWRwf",
            "invId": "1234829",
            "paymentMethod": "BankCard",
            "incSum": "10.00",
            "state": "OK",
        },
    }
    header = {"typ": "JWT", "alg": "RS256"}
    vectors = {}
    with tempfile.TemporaryDirectory(prefix="robokassa-result-url2-") as temporary:
        temporary = Path(temporary)
        key = temporary / "key.pem"
        for name in ["trusted", "other", "weak"]:
            size = "1024" if name == "weak" else "2048"
            openssl("genpkey", "-algorithm", "RSA", "-pkeyopt", f"rsa_keygen_bits:{size}", "-out", key)
            certificate = destination / f"{name}.pem"
            openssl("req", "-new", "-x509", "-key", key, "-sha256", "-days", "3650",
                    "-subj", f"/CN=robokassa-sdk-test-{name}", "-out", certificate)
            if name == "trusted":
                trusted_key = temporary / "trusted-key.pem"
                trusted_key.write_bytes(key.read_bytes())
                openssl("x509", "-in", certificate, "-outform", "DER", "-out", destination / "trusted.der")
            if name == "weak":
                signed = encoded(compact(header)) + b"." + encoded(compact(payload))
                vectors["weak_key"] = (signed + b"." + encoded(openssl("dgst", "-sha256", "-sign", key, data=signed))).decode()

        def signed(name, *, body=None, jose=None):
            body = compact(payload) if body is None else body
            jose = compact(header) if jose is None else jose
            content = encoded(jose) + b"." + encoded(body)
            signature = openssl("dgst", "-sha256", "-sign", trusted_key, data=content)
            vectors[name] = (content + b"." + encoded(signature)).decode()

        def changed(name, section, field, value):
            value_payload = copy.deepcopy(payload)
            value_payload[section][field] = value
            signed(name, body=compact(value_payload))

        signed("ok")
        changed("hold", "data", "state", "HOLD")
        changed("unknown_state", "data", "state", "NEW_PROVIDER_STATE")
        changed("lowercase_ok", "data", "state", "ok")
        changed("exact_sum", "data", "incSum", "123456789012345.1234567")
        changed("zero_sum", "data", "incSum", "0.000000")
        changed("leading_invoice_id", "data", "invId", "0001234829")
        changed("max_invoice_id", "data", "invId", "9223372036854775807")
        changed("unknown_version", "header", "version", "1.1.0")
        changed("wrong_shop", "data", "shop", "another-shop")
        changed("shop_case", "data", "shop", "MY-SHOP")
        changed("empty_key", "data", "opKey", "   ")
        changed("empty_version", "header", "version", "")
        changed("other_type", "header", "type", "SomeOtherNotification")
        for name, value in [("timestamp_text", "yesterday"), ("timestamp_overflow", "9223372036854775808"),
                            ("timestamp_fraction", "1691186412.0"), ("timestamp_range", "9223372036854775807"),
                            ("timestamp_number", 1691186412)]:
            changed(name, "header", "timestamp", value)
        for name, value in [("id_zero", "0"), ("id_negative", "-1"), ("id_overflow", "9223372036854775808"),
                            ("id_empty", ""), ("id_number", 1234829), ("id_plus", "+1234829")]:
            changed(name, "data", "invId", value)
        for name, value in [("sum_number", 10), ("sum_empty", ""), ("sum_invalid", "NaN"),
                            ("sum_overflow", "79228162514264337593543950336"),
                            ("sum_precision", "0.00000000000000000000000000001"), ("sum_null", None)]:
            changed(name, "data", "incSum", value)
        changed("state_number", "data", "state", 100)
        changed("state_null", "data", "state", None)
        for section in ["header", "data"]:
            for field in payload[section]:
                value = copy.deepcopy(payload)
                del value[section][field]
                signed(f"missing_{field}", body=compact(value))
        signed("duplicate_shop", body=compact(payload).replace(b'"shop":"my-shop"', b'"shop":"my-shop","shop":"another-shop"'))
        signed("duplicate_state", body=compact(payload).replace(b'"state":"OK"', b'"state":"HOLD","state":"OK"'))
        signed("duplicate_type", body=compact(payload).replace(b'"type":"PaymentStateNotification"', b'"type":"Other","type":"PaymentStateNotification"'))
        signed("invalid_payload_json", body=b'{"header":')
        signed("no_header", body=compact({"data": payload["data"]}))
        signed("no_data", body=compact({"header": payload["header"]}))
        signed("no_typ", jose=b'{"alg":"RS256"}')
        signed("bad_typ", jose=b'{"alg":"RS256","typ":"other"}')
        signed("null_typ", jose=b'{"alg":"RS256","typ":null}')
        signed("duplicate_alg", jose=b'{"alg":"none","alg":"RS256"}')
        signed("missing_alg", jose=b'{"typ":"JWT"}')
        for algorithm in ["none", "HS256", "RS384", "RS512", "PS256", "rs256"]:
            signed(f"alg_{algorithm}", jose=compact({"alg": algorithm, "typ": "JWT"}))
        for name, extension in [("critical", {"crit": ["custom"], "custom": True}),
                                ("critical_empty", {"crit": []}), ("critical_null", {"crit": None}),
                                ("b64_false", {"b64": False}), ("b64_true", {"b64": True})]:
            signed(name, jose=compact({**header, **extension}))
        signed("untrusted_key_headers", jose=compact({**header, "jku": "https://untrusted.invalid/keys", "jwk": {}, "x5u": "file:///etc/passwd", "x5c": ["not-a-certificate"], "kid": "untrusted"}))
        extra = copy.deepcopy(payload)
        extra["data"]["newField"] = {"текст": "новые данные"}
        signed("extra_whitespace_unicode", body=json.dumps(extra, ensure_ascii=False, indent=2).encode())
        content = encoded(compact({"typ": "JWT", "alg": "HS256"})) + b"." + encoded(compact(payload))
        signature = hmac.new((destination / "trusted.pem").read_bytes(), content, hashlib.sha256).digest()
        vectors["hmac_with_certificate"] = (content + b"." + encoded(signature)).decode()

    (destination / "vectors.json").write_text(json.dumps(vectors, indent=2) + "\n")


if __name__ == "__main__":
    generate()
