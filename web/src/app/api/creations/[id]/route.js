import { NextResponse } from "next/server";
import { getServerSession } from "next-auth/next";
import { authOptions } from "@/lib/auth";
import { prisma } from "@/lib/prisma";
import { syncCreation, resolveApiKey } from "@/lib/services/muapi";

export async function GET(req, { params }) {
  try {
    const session = await getServerSession(authOptions);

    if (!session?.user) {
      return new NextResponse("Unauthorized", { status: 401 });
    }

    const { id } = await params;

    let creation = await prisma.creation.findUnique({
      where: { 
        id,
        userId: session.user.id // Security check
      }
    });

    if (!creation) {
      return new NextResponse("Not Found", { status: 404 });
    }

    // Webhook gelmediyse durumu MuAPI'den sorgula
    creation = await syncCreation(creation, resolveApiKey(session));

    if (creation && creation.inputImages) {
      let imagesList = [];
      try {
        imagesList = JSON.parse(creation.inputImages);
        if (!Array.isArray(imagesList)) {
          imagesList = [creation.inputImages];
        }
      } catch {
        imagesList = creation.inputImages.split(",").map(url => url.trim()).filter(Boolean);
      }
      creation.inputImages = imagesList;
    }

    return NextResponse.json(creation);

  } catch (error) {
    console.error("[CREATION_GET_ERROR]", error);
    return NextResponse.json({ error: "Internal Server Error" }, { status: 500 });
  }
}

export async function DELETE(req, { params }) {
  try {
    const session = await getServerSession(authOptions);

    if (!session?.user) {
      return new NextResponse("Unauthorized", { status: 401 });
    }

    const { id } = await params;

    // Sadece kendi kaydını silebilir
    const result = await prisma.creation.deleteMany({
      where: { id, userId: session.user.id }
    });

    if (result.count === 0) {
      return new NextResponse("Not Found", { status: 404 });
    }

    return NextResponse.json({ success: true });
  } catch (error) {
    console.error("[CREATION_DELETE_ERROR]", error);
    return NextResponse.json({ error: "Internal Server Error" }, { status: 500 });
  }
}
