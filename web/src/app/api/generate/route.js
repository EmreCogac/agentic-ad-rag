import { NextResponse } from "next/server";
import { getServerSession } from "next-auth/next";
import { authOptions } from "@/lib/auth";
import { prisma } from "@/lib/prisma";

const MODEL_ENDPOINTS = {
  "grok-video": "https://api.muapi.ai/api/v1/grok-imagine-image-to-video",
  "veo-3-1": "https://api.muapi.ai/api/v1/veo3.1-image-to-video",
  "happy-horse": "https://api.muapi.ai/api/v1/happy-horse-1-image-to-video-720p",
  "seedance-2": "https://api.muapi.ai/api/v1/seedance-2-image-to-video"
};

export async function POST(req) {
  try {
    const session = await getServerSession(authOptions);

    if (!session?.user) {
      return new NextResponse("Unauthorized", { status: 401 });
    }

    const body = await req.json();
    const { modelId, prompt, settings, images } = body;

    const headerApiKey = req.headers.get("x-custom-api-key");
    const customApiKey = headerApiKey || body.customApiKey || session.user.customApiKey || null;
    const isUsingCustomKey = Boolean(customApiKey && customApiKey.trim().length > 0);

    const apiKey = isUsingCustomKey ? customApiKey.trim() : process.env.UGC_API_KEY;
    if (!apiKey) {
      return new NextResponse("API anahtarı ayarlanmamış. Özel API anahtarı ekleyin veya .env içinde UGC_API_KEY girin.", { status: 500 });
    }

    const endpoint = MODEL_ENDPOINTS[modelId];
    if (!endpoint) {
      return new NextResponse("Geçersiz model seçildi", { status: 400 });
    }

    // Calculate required credits
    let requiredCredits = 10;
    const duration = typeof settings.duration === "number" ? settings.duration : 5;
    const resolution = settings.resolution || "";

    if (modelId === "grok-video") {
      const grokDuration = typeof settings.duration === "number" ? settings.duration : 6;
      const rate = resolution === "720p" ? 10 : 5;
      requiredCredits = grokDuration * rate;
    } else if (modelId === "veo-3-1") {
      const veoDuration = typeof settings.duration === "number" ? settings.duration : 8;
      let rate = 500;
      if (resolution === "1080p") rate = 650;
      else if (resolution === "4k") rate = 740;
      requiredCredits = veoDuration * rate;
    } else if (modelId === "happy-horse") {
      requiredCredits = duration * 36;
    } else if (modelId === "seedance-2") {
      requiredCredits = duration * 50;
    }

    if (isUsingCustomKey) {
      requiredCredits = 0;
    }

    // Check credits if not using custom key
    if (!isUsingCustomKey) {
      const user = await prisma.user.findUnique({
        where: { id: session.user.id },
        select: { credits: true }
      });

      if (!user || user.credits < requiredCredits) {
        return NextResponse.json({ error: `Yetersiz kredi. Bu işlem ${requiredCredits} kredi gerektiriyor, mevcut krediniz ${user?.credits || 0}.` }, { status: 403 });
      }
    }

    // Tüm modeller görselden videoya çalışır: en az 1, en fazla 7 görsel gerekli
    if (!Array.isArray(images) || images.length < 1 || images.length > 7) {
      return NextResponse.json(
        { error: "Lütfen üretmeden önce 1 ila 7 referans görseli yükleyin." },
        { status: 400 }
      );
    }

    // Webhook yalnızca WEBHOOK_URL gerçek bir http(s) adresiyse ve secret tanımlıysa gönderilir
    const webhookBase = (process.env.WEBHOOK_URL || "").trim().replace(/\/$/, "");
    const webhookUrl =
      /^https?:\/\//.test(webhookBase) && process.env.WEBHOOK_SECRET
        ? `${webhookBase}/api/webhook/muapi?token=${encodeURIComponent(process.env.WEBHOOK_SECRET)}`
        : undefined;

    // Prepare payload based on MUAPI specs
    const payload = {
      prompt,
      images_list: images,
      image_url: images[0], // Some models require image_url
      ...(webhookUrl ? { webhook_url: webhookUrl } : {}),
      ...settings
    };

    // Call MUAPI
    const response = await fetch(endpoint, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        "x-api-key": apiKey
      },
      body: JSON.stringify(payload)
    });

    if (!response.ok) {
      const errorText = await response.text();
      console.error("[MUAPI_REQUEST_FAILED]", response.status, errorText);
      // İstemciye payload'ı (token vb.) sızdırmadan sadece hata mesajlarını ilet
      let detail = "";
      try {
        const parsed = JSON.parse(errorText);
        if (Array.isArray(parsed.detail)) {
          detail = parsed.detail.map((d) => d.msg).filter(Boolean).join("; ");
        } else if (typeof parsed.detail === "string") {
          detail = parsed.detail;
        }
      } catch {}
      throw new Error(`MuAPI isteği başarısız (${response.status})${detail ? `: ${detail}` : ""}`);
    }

    const data = await response.json();

    // Create entry in DB
    const creation = await prisma.creation.create({
      data: {
        userId: session.user.id,
        type: "video",
        title: prompt.substring(0, 50) + "...",
        prompt: prompt,
        requestId: data.request_id || data.id,
        status: "processing",
        modelId: modelId,
        aspectRatio: settings.aspect_ratio,
        resolution: settings.resolution,
        duration: settings.duration,
        mode: settings.mode,
        inputImages: images && images.length > 0 ? JSON.stringify(images) : null
      }
    });

    // Deduct required credits if not using custom key
    if (!isUsingCustomKey && requiredCredits > 0) {
      await prisma.user.update({
        where: { id: session.user.id },
        data: { credits: { decrement: requiredCredits } }
      });
    }

    return NextResponse.json({ 
      success: true, 
      creationId: creation.id,
      requestId: creation.requestId 
    });

  } catch (error) {
    console.error("[GENERATE_ERROR]", error);
    return NextResponse.json({ error: error.message || "Internal Error" }, { status: 500 });
  }
}
