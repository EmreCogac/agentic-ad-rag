import CredentialsProvider from "next-auth/providers/credentials";
import { timingSafeEqual } from "crypto";
import { prisma } from "./prisma";

// Tek kullanıcılı kurulum: giriş bilgileri sadece .env'den gelir.
// Google/OAuth ve adapter yok -> kayıt olma ya da başka kullanıcı oluşturma yolu yok.
const adminEmail = () => (process.env.ADMIN_EMAIL || "").trim().toLowerCase();
const adminPassword = () => process.env.ADMIN_PASSWORD || "";

function safeEqual(a, b) {
  const ba = Buffer.from(String(a));
  const bb = Buffer.from(String(b));
  if (ba.length !== bb.length) {
    // Süre farkı sızmasın diye yine de bir karşılaştırma yap
    timingSafeEqual(bb, bb);
    return false;
  }
  return timingSafeEqual(ba, bb);
}

export const authOptions = {
  session: {
    strategy: "jwt",
    maxAge: 60 * 60 * 24 * 7,
  },
  providers: [
    CredentialsProvider({
      id: "credentials",
      name: "Email & Password",
      credentials: {
        email: { label: "Email", type: "text" },
        password: { label: "Password", type: "password" },
      },
      async authorize(credentials) {
        const email = adminEmail();
        const password = adminPassword();
        // .env doldurulmadıysa kimse giriş yapamaz
        if (!email || !password) {
          throw new Error("Login is not configured");
        }

        const inEmail = String(credentials?.email || "").trim().toLowerCase();
        const inPassword = String(credentials?.password || "");

        const emailOk = safeEqual(inEmail, email);
        const passwordOk = safeEqual(inPassword, password);
        if (!emailOk || !passwordOk) {
          throw new Error("Invalid email or password");
        }

        // Veritabanındaki tek kullanıcı kaydı (kredi/üretim geçmişi için gerekli).
        // Başka bir e-posta için kayıt asla oluşturulmaz.
        const user = await prisma.user.upsert({
          where: { email },
          update: {},
          create: { email, name: "Admin", credits: 1000000 },
        });

        return {
          id: user.id,
          name: user.name,
          email: user.email,
          image: user.image || null,
          credits: user.credits,
          customApiKey: user.customApiKey || null,
        };
      },
    }),
  ],
  callbacks: {
    async signIn({ user }) {
      return Boolean(user?.email) && user.email.toLowerCase() === adminEmail();
    },
    async jwt({ token, user, trigger, session }) {
      if (user) {
        token.id = user.id;
        token.email = user.email;
        token.credits = user.credits;
        token.customApiKey = user.customApiKey;
      }
      if (trigger === "update" && session) {
        if (session.customApiKey !== undefined) token.customApiKey = session.customApiKey;
        if (session.credits !== undefined) token.credits = session.credits;
      }
      const userId = token.id || token.sub;
      if (userId) {
        token.id = userId;
        try {
          const dbUser = await prisma.user.findUnique({
            where: { id: userId },
            select: { credits: true, customApiKey: true },
          });
          if (dbUser) {
            token.credits = dbUser.credits;
            token.customApiKey = dbUser.customApiKey;
          }
        } catch (err) {}
      }
      return token;
    },
    async session({ session, token }) {
      // Eski/başka bir oturum (admin olmayan) kullanıcı bilgisi taşımaz -> tüm API'ler 401 döner
      if (!token?.email || String(token.email).toLowerCase() !== adminEmail()) {
        return { expires: session.expires };
      }
      if (session.user) {
        session.user.id = token.id || token.sub;
        session.user.credits = token.credits;
        session.user.customApiKey = token.customApiKey;
        session.user.isApiKeyUser = Boolean(token.customApiKey);
      }
      return session;
    },
  },
  secret: process.env.NEXTAUTH_SECRET,
  pages: {
    signIn: "/login",
  },
};

export default authOptions;
