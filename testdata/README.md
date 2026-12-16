# Test data

`phone-access-test-key.der` is an RSA private key made only for the unit tests in
`src/phone_auth.rs`: they sign test Cloudflare Access passes with it and check them against
its public part (`phone-access-test-key.n`, the base64url modulus). It protects nothing and is
never used by the app.
