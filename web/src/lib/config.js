const config = {
  appName: "Ayzek Video Üretici - Nizip AI",
  auth: {
    secret: process.env.NEXTAUTH_SECRET,
    url: process.env.NEXTAUTH_URL || "http://localhost:3000",
    webhook_url: process.env.WEBHOOK_URL || process.env.NEXTAUTH_URL || "http://localhost:3000",
  },
  ai: {
    apiKey: process.env.MUAPIAPP_API_KEY,
    generationCost: 10,
    model: "gpt-4o",
  },
};

export default config;
