import { NextResponse } from "next/server";
import { getServerSession } from "next-auth/next";
import { authOptions } from "@/lib/auth";

export async function POST(req) {
  try {
    const session = await getServerSession(authOptions);

    if (!session?.user) {
      return new NextResponse("Unauthorized", { status: 401 });
    }

    const formData = await req.formData();
    const file = formData.get("file");

    if (!file) {
      return new NextResponse("Dosya seçilmedi", { status: 400 });
    }

    // Kullanıcının kendi (Custom) API anahtarı varsa onu kullan, yoksa .env'deki anahtara düş
    const apiKey = (session.user.customApiKey || "").trim() || process.env.UGC_API_KEY;
    if (!apiKey) {
      return new NextResponse("API anahtarı ayarlanmamış. Özel API anahtarı ekleyin veya .env içinde UGC_API_KEY girin.", { status: 500 });
    }

    // Prepare for MuAPI
    const muapiFormData = new FormData();
    muapiFormData.append("file", file);

    const response = await fetch("https://api.muapi.ai/api/v1/upload_file", {
      method: "POST",
      headers: {
        "x-api-key": apiKey,
      },
      body: muapiFormData,
    });

    if (!response.ok) {
      const errorText = await response.text();
      throw new Error(`MuAPI yükleme hatası: ${response.status} ${errorText}`);
    }

    const data = await response.json();
    // Expected response format: { url: "...", file_id: "..." }
    return NextResponse.json(data);
  } catch (error) {
    console.error("[UPLOAD_ERROR]", error);
    return new NextResponse(error.message || "Internal Error", { status: 500 });
  }
}
