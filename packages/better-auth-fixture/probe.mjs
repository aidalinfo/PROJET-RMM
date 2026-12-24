// Sonde D2 (ADR 0002) : monte une VRAIE instance Better Auth (plugins organization, admin, jwt) sur
// l'adaptateur mémoire, déroule inscription → connexion → organisation active → /api/auth/token →
// /api/auth/jwks en appelant `auth.handler` avec des `Request` (aucun port ouvert), puis écrit sur
// stdout un JSON consommé par le test d'intégration Rust (crates/server-auth/tests/better_auth.rs).
//
// Le secret de l'instance est tiré au hasard à chaque exécution : aucun secret dans le code (S11).
// Rien d'autre que le JSON final ne doit sortir sur stdout : les journaux vont sur stderr.

import { randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";
import { betterAuth } from "better-auth";
import { memoryAdapter } from "better-auth/adapters/memory";
import { admin, jwt, organization } from "better-auth/plugins";

console.log = console.error;

const BASE_URL = "http://localhost:3000";
const ISSUER = "https://console.rmm.test";
const AUDIENCE = "rmm-server";

const db = {
  user: [],
  session: [],
  account: [],
  verification: [],
  organization: [],
  member: [],
  invitation: [],
  jwks: [],
};

const auth = betterAuth({
  baseURL: BASE_URL,
  secret: randomBytes(32).toString("base64url"),
  database: memoryAdapter(db),
  emailAndPassword: { enabled: true },
  telemetry: { enabled: false },
  logger: { level: "error" },
  plugins: [
    organization(),
    admin(),
    jwt({
      jwt: {
        issuer: ISSUER,
        audience: AUDIENCE,
        expirationTime: "300s",
        // Le payload porte l'identité, le rôle global (plugin admin), l'organisation active et le rôle
        // dans cette organisation (CDC §4.6.2, « ce qui circule »). `sub` = identifiant utilisateur,
        // ajouté par le plugin.
        definePayload: async ({ user, session }) => {
          const orgId = session.activeOrganizationId ?? null;
          let orgRole = null;
          if (orgId) {
            const ctx = await auth.$context;
            const member = await ctx.adapter.findOne({
              model: "member",
              where: [
                { field: "organizationId", value: orgId },
                { field: "userId", value: user.id },
              ],
            });
            orgRole = member?.role ?? null;
          }
          return {
            email: user.email,
            role: user.role ?? null,
            org_id: orgId,
            org_role: orgRole,
          };
        },
      },
    }),
  ],
});

/** Petit pot à cookies : garde la dernière valeur de chaque cookie posé par Better Auth. */
const jar = new Map();

function storeCookies(res) {
  for (const line of res.headers.getSetCookie()) {
    const [pair] = line.split(";");
    const idx = pair.indexOf("=");
    jar.set(pair.slice(0, idx).trim(), pair.slice(idx + 1).trim());
  }
}

function cookieHeader() {
  return [...jar].map(([k, v]) => `${k}=${v}`).join("; ");
}

async function call(method, path, body) {
  const headers = { origin: BASE_URL };
  if (jar.size > 0) headers.cookie = cookieHeader();
  if (body !== undefined) headers["content-type"] = "application/json";
  const res = await auth.handler(
    new Request(`${BASE_URL}/api/auth${path}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    }),
  );
  storeCookies(res);
  const text = await res.text();
  if (!res.ok) {
    throw new Error(`${method} ${path} → HTTP ${res.status} : ${text}`);
  }
  return { res, json: text ? JSON.parse(text) : null };
}

const email = "operateur@rmm.test";
// Mot de passe jetable, tiré au hasard : l'instance est en mémoire et disparaît avec le processus.
const password = randomBytes(18).toString("base64url");

await call("POST", "/sign-up/email", { email, password, name: "Opératrice de test" });
jar.clear();
const signIn = await call("POST", "/sign-in/email", { email, password });
const userId = signIn.json.user.id;

// Jeton émis AVANT toute organisation active : sert au test C1 (la console doit le refuser).
const tokenWithoutOrg = (await call("GET", "/token")).json.token;

const org = await call("POST", "/organization/create", { name: "Client A", slug: "client-a" });
const orgId = org.json.id;
await call("POST", "/organization/set-active", { organizationId: orgId });

const session = await call("GET", "/get-session");
const token = (await call("GET", "/token")).json.token;
const jwks = (await call("GET", "/jwks")).json;

const sessionCookieName = [...jar.keys()].find((k) => k.endsWith("session_token"));
if (!sessionCookieName) throw new Error("cookie de session introuvable");
const sessionCookie = decodeURIComponent(jar.get(sessionCookieName));

const member = db.member.find((m) => m.organizationId === orgId && m.userId === userId);
const user = db.user.find((u) => u.id === userId);

const betterAuthVersion = JSON.parse(
  readFileSync(new URL("./node_modules/better-auth/package.json", import.meta.url), "utf8"),
).version;

process.stdout.write(
  `${JSON.stringify({
    betterAuthVersion,
    token,
    tokenWithoutOrg,
    // Valeur brute du cookie de session (`<jeton>.<signature HMAC>`) et jeton de session nu.
    sessionToken: sessionCookie,
    sessionTokenRaw: session.json.session.token,
    sessionCookieName,
    // En-tête posé par le plugin jwt sur /get-session : un second chemin pour obtenir le même JWT.
    getSessionJwt: session.res.headers.get("set-auth-jwt"),
    jwks,
    expected: {
      sub: userId,
      email,
      orgId,
      orgRole: member?.role ?? null,
      userRole: user?.role ?? null,
      iss: ISSUER,
      aud: AUDIENCE,
    },
  })}\n`,
);
