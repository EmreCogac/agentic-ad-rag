import { prisma } from "../prisma";

export const ACTIVE_STATUSES = ["processing", "pending", "starting", "queued"];

// Kullanıcının kendi MuAPI anahtarı varsa onu, yoksa .env'deki anahtarı kullan
export function resolveApiKey(session) {
  const custom = (session?.user?.customApiKey || "").trim();
  return custom || process.env.UGC_API_KEY || "";
}

// MuAPI'den üretimin durumunu sorgular ve veritabanını günceller (webhook gelmediyse yedek yol)
export async function syncCreation(creation, apiKey) {
  if (!creation?.requestId || !ACTIVE_STATUSES.includes(creation.status) || !apiKey) {
    return creation;
  }
  try {
    const res = await fetch(
      `https://api.muapi.ai/api/v1/predictions/${encodeURIComponent(creation.requestId)}/result`,
      { method: "GET", headers: { "x-api-key": apiKey } }
    );
    if (!res.ok) {
      console.error("[MUAPI_POLL_FAILED]", creation.requestId, res.status);
      return creation;
    }
    const data = await res.json();
    const upstream = data.status || "processing";

    if (upstream === "failed" || (data.error && data.error !== "")) {
      return await prisma.creation.update({
        where: { id: creation.id },
        data: { status: "failed", error: data.error || "Generation failed" },
      });
    }
    if (upstream === "completed" || (data.outputs && data.outputs.length > 0)) {
      return await prisma.creation.update({
        where: { id: creation.id },
        data: { status: "completed", url: data.outputs?.[0] || null },
      });
    }
    if (upstream !== creation.status) {
      return await prisma.creation.update({
        where: { id: creation.id },
        data: { status: upstream },
      });
    }
  } catch (err) {
    console.error("[MUAPI_POLL_ERROR]", err);
  }
  return creation;
}
