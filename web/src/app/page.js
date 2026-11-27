"use client";

import { useSession, signIn, signOut } from "next-auth/react";
import {
  FiArrowUp,
  FiVideo,
  FiLogOut,
  FiLayout,
  FiX,
  FiSearch,
  FiChevronDown,
  FiCamera,
  FiZap,
  FiImage,
  FiPlus,
  FiLoader,
  FiTrash2,
  FiRotateCcw,
  FiMenu,
} from "react-icons/fi";
import { useEffect, useState, useRef } from "react";
import { motion, AnimatePresence } from "framer-motion";
import { FaCoins } from "react-icons/fa";
import Link from "next/link";
import { useRouter } from "next/navigation";

const MODELS = [
  {
    id: "grok-video",
    name: "Grok Video",
    type: "MODEL",
    icon: FiVideo,
    description:
      "xAI'ın Grok video modeli. Görselden video üretir.",
    api: "https://api.muapi.ai/api/v1/grok-imagine-image-to-video",
    params: {
      aspect_ratio: {
        options: ["9:16", "16:9", "2:3", "3:2", "1:1"],
        default: "2:3",
      },
      mode: { options: ["fun", "normal", "spicy"], default: "normal" },
      resolution: { options: ["480p", "720p"], default: "480p" },
      duration: { min: 6, max: 30, default: 6 },
    },
  },
  {
    id: "veo-3-1",
    name: "Veo 3.1",
    type: "MODEL",
    icon: FiVideo,
    description:
      "Google'ın gerçekçi hareketlerle yüksek kaliteli video modeli.",
    api: "https://api.muapi.ai/api/v1/veo3.1-image-to-video",
    params: {
      aspect_ratio: { options: ["16:9", "9:16"], default: "16:9" },
      duration: { options: [8], default: 8 },
      resolution: { options: ["720p", "1080p", "4k"], default: "720p" },
    },
  },
  {
    id: "happy-horse",
    name: "Happy Horse 1",
    type: "MODEL",
    icon: FiZap,
    description: "Gerçekçi hareketler için hızlı ve etkileyici animasyon modeli.",
    api: "https://api.muapi.ai/api/v1/happy-horse-1-image-to-video-720p",
    params: {
      aspect_ratio: {
        options: ["16:9", "9:16", "1:1", "4:3", "3:4"],
        default: "16:9",
      },
      duration: { min: 3, max: 15, default: 5 },
    },
  },
  {
    id: "seedance-2",
    name: "Seedance 2",
    type: "MODEL",
    icon: FiVideo,
    description: "Karakter referansı destekleyen gelişmiş video animasyon modeli.",
    api: "https://api.muapi.ai/api/v1/seedance-2-image-to-video",
    params: {
      aspect_ratio: {
        options: ["21:9", "16:9", "4:3", "1:1", "3:4", "9:16"],
        default: "16:9",
      },
      duration: { min: 4, max: 15, default: 5 },
    },
  }
];

const PARAM_LABELS = {
  aspect_ratio: "En/boy",
  mode: "Mod",
  resolution: "Çözünürlük",
  duration: "Süre",
};

function CustomDropdown({ label, value, options, onChange, unit = "" }) {
  const [isOpen, setIsOpen] = useState(false);
  const containerRef = useRef(null);

  return (
    <div
      ref={containerRef}
      className="relative"
      onBlur={(e) => {
        if (!containerRef.current.contains(e.relatedTarget)) {
          setIsOpen(false);
        }
      }}
    >
      <button
        onClick={() => setIsOpen(!isOpen)}
        className={`flex items-center gap-1.5 px-3 py-1 rounded transition-all hover:bg-glass-hover ${isOpen ? "bg-glass-hover" : ""}`}
      >
        <span className="text-xs font-medium text-secondary-text capitalize">
          {label}
        </span>
        <span className="text-xs font-medium text-primary-text">
          {value}
          {unit}
        </span>
        <FiChevronDown
          className={`text-xs text-secondary-text transition-transform ${isOpen ? "rotate-180" : ""}`}
        />
      </button>

      {isOpen && (
        <div className="absolute bottom-full left-0 mb-2 bg-bg-card border border-divider rounded shadow-[0_20px_50px_rgba(0,0,0,0.3)] z-[10000]">
          {options.map((opt) => (
            <button
              key={opt}
              onClick={() => {
                onChange(opt);
                setIsOpen(false);
              }}
              className={`w-full text-left px-4 py-2 text-xs font-bold hover:bg-glass-hover transition-colors ${opt === value ? "text-primary-text bg-glass-hover" : "text-secondary-text"}`}
            >
              {opt}
              {unit}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

function RangeParameter({ label, value, min, max, unit = "", onChange }) {
  const [isOpen, setIsOpen] = useState(false);
  const containerRef = useRef(null);

  return (
    <div
      ref={containerRef}
      className="relative"
      onBlur={(e) => {
        if (!containerRef.current.contains(e.relatedTarget)) {
          setIsOpen(false);
        }
      }}
    >
      <button
        onClick={() => setIsOpen(!isOpen)}
        className={`flex items-center gap-1.5 px-3 py-1 rounded transition-all hover:bg-glass-hover ${isOpen ? "bg-glass-hover" : ""}`}
      >
        <span className="text-xs font-medium text-secondary-text">{label}</span>
        <span className="text-xs font-medium text-primary-text">
          {value}
          {unit}
        </span>
        <FiChevronDown
          className={`text-xs text-secondary-text transition-transform ${isOpen ? "rotate-180" : ""}`}
        />
      </button>

      {isOpen && (
        <div className="absolute bottom-full right-0 mb-2 w-56 bg-bg-card border border-divider rounded shadow-[0_20px_50px_rgba(0,0,0,0.3)] p-5 z-[10000]">
          <div className="flex items-center justify-between mb-4">
            <span className="text-xs font-medium text-secondary-text">{label}</span>
            <span className="text-xs font-medium text-primary-text">
              {value}
              {unit}
            </span>
          </div>
          <input
            type="range"
            min={min}
            max={max}
            value={value}
            onChange={(e) => onChange(parseInt(e.target.value))}
            className="w-full h-1.5 bg-divider rounded-full appearance-none cursor-pointer accent-primary"
          />
        </div>
      )}
    </div>
  );
}

export default function Home() {
  const { data: session, status } = useSession();
  const [isProfileOpen, setIsProfileOpen] = useState(false);
  const [isModelsModalOpen, setIsModelsModalOpen] = useState(false);

  const [selectedModel, setSelectedModel] = useState(MODELS[0]);
  const [modelSettings, setModelSettings] = useState({});
  const [isGenerating, setIsGenerating] = useState(false);
  const [uploadedImages, setUploadedImages] = useState([]);
  const [prompt, setPrompt] = useState("");
  const [creations, setCreations] = useState([]);
  const [historyLoaded, setHistoryLoaded] = useState(false);
  const [selectedId, setSelectedId] = useState(null);
  const [sidebarOpen, setSidebarOpen] = useState(false);
  const fileInputRef = useRef(null);
  const router = useRouter();

  // Giriş yapılmadıysa sohbet ekranını gösterme, login sayfasına yönlendir
  useEffect(() => {
    if (status === "unauthenticated") router.replace("/login");
  }, [status, router]);

  const ACTIVE_STATUSES = ["processing", "pending", "starting", "queued"];

  // Geçmişi yükle (en yeniden eskiye). Sunucu devam eden işlerin durumunu da günceller.
  const loadCreations = async () => {
    try {
      const res = await fetch("/api/creations");
      if (res.ok) {
        const data = await res.json();
        setCreations(data);
      }
    } catch (error) {
      console.error("Failed to load history:", error);
    } finally {
      setHistoryLoaded(true);
    }
  };

  useEffect(() => {
    if (status === "authenticated") loadCreations();
  }, [status]);

  // Devam eden üretim varken 4 sn'de bir yenile
  const hasActive = creations.some((c) => ACTIVE_STATUSES.includes(c.status));
  useEffect(() => {
    if (!hasActive) return;
    const interval = setInterval(loadCreations, 4000);
    return () => clearInterval(interval);
  }, [hasActive]);

  const selected = creations.find((c) => c.id === selectedId) || null;

  const selectCreation = (id) => {
    setSelectedId(id);
    setSidebarOpen(false);
  };

  const startNewGeneration = () => {
    setSelectedId(null);
    setPrompt("");
    setSidebarOpen(false);
  };

  const deleteCreation = async (id) => {
    if (!window.confirm("Bu üretim geçmişten silinsin mi?")) return;
    try {
      const res = await fetch(`/api/creations/${id}`, { method: "DELETE" });
      if (!res.ok) throw new Error("Silme başarısız");
      setCreations((prev) => prev.filter((c) => c.id !== id));
      if (selectedId === id) setSelectedId(null);
    } catch (error) {
      console.error(error);
      alert("Bu üretim silinemedi.");
    }
  };

  useEffect(() => {
    if (selectedModel.params) {
      const defaults = {};
      Object.keys(selectedModel.params).forEach((key) => {
        defaults[key] = selectedModel.params[key].default;
      });
      setModelSettings(defaults);
    }
  }, [selectedModel]);

  const getRequiredCredits = () => {
    const duration = typeof modelSettings.duration === "number" ? modelSettings.duration : 5;
    const resolution = modelSettings.resolution || "";

    if (selectedModel.id === "grok-video") {
      const grokDuration = typeof modelSettings.duration === "number" ? modelSettings.duration : 6;
      const rate = resolution === "720p" ? 10 : 5;
      return grokDuration * rate;
    }

    if (selectedModel.id === "veo-3-1") {
      const veoDuration = typeof modelSettings.duration === "number" ? modelSettings.duration : 8;
      let rate = 500;
      if (resolution === "1080p") rate = 650;
      else if (resolution === "4k") rate = 740;
      return veoDuration * rate;
    }

    if (selectedModel.id === "happy-horse") {
      return duration * 36;
    }

    if (selectedModel.id === "seedance-2") {
      return duration * 50;
    }

    return 10;
  };


  const handleImageUpload = async (e) => {
    const files = Array.from(e.target.files);
    if (uploadedImages.length + files.length > 7) {
      alert("En fazla 7 görsel yükleyebilirsiniz.");
      return;
    }

    const newImages = files.map(file => ({
      id: Math.random().toString(36).substr(2, 9),
      file,
      preview: URL.createObjectURL(file),
      status: 'uploading'
    }));

    setUploadedImages(prev => [...prev, ...newImages]);

    for (const img of newImages) {
      try {
        const formData = new FormData();
        formData.append("file", img.file);

        const response = await fetch('/api/upload', {
          method: 'POST',
          body: formData
        });

        if (!response.ok) throw new Error("Yükleme başarısız");

        const data = await response.json();
        
        setUploadedImages(prev => prev.map(p => 
          p.id === img.id ? { ...p, status: 'ready', url: data.url } : p
        ));
      } catch (error) {
        console.error("Upload error:", error);
        setUploadedImages(prev => prev.map(p => 
          p.id === img.id ? { ...p, status: 'error' } : p
        ));
      }
    }
  };

  const removeImage = (id) => {
    setUploadedImages(prev => prev.filter(img => img.id !== id));
  };

  const handleGenerate = async () => {
    if (!prompt.trim()) return;
    if (uploadedImages.some(img => img.status === 'uploading')) {
      alert("Lütfen görsellerin yüklenmesini bekleyin.");
      return;
    }

    if (uploadedImages.some(img => img.status === 'error')) {
      alert("Bir görsel yüklenemedi. Lütfen silip tekrar yükleyin.");
      return;
    }

    setIsGenerating(true);
    
    try {
      const response = await fetch('/api/generate', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          modelId: selectedModel.id,
          prompt,
          settings: modelSettings,
          images: uploadedImages.filter(img => img.status === 'ready').map(img => img.url)
        })
      });

      const data = await response.json();
      if (data.error) throw new Error(data.error);
      
      setPrompt("");
      await loadCreations();
      setSelectedId(data.creationId);
    } catch (error) {
      console.error('Generation failed:', error);
      alert(error.message);
    } finally {
      setIsGenerating(false);
    }
  };

  if (status === "loading" || status === "unauthenticated") {
    return (
      <div className="h-full w-full flex items-center justify-center bg-solid-bg">
        <FiLoader className="w-6 h-6 animate-spin text-muted" />
      </div>
    );
  }

  // Geçmişteki bir mesajın prompt'unu, modelini ve ayarlarını kutuya geri doldur
  const reuseCreation = (c) => {
    const model = MODELS.find((m) => m.id === c.modelId);
    if (model) setSelectedModel(model);
    setPrompt(c.prompt || "");
    const restored = {};
    if (c.aspectRatio) restored.aspect_ratio = c.aspectRatio;
    if (c.resolution) restored.resolution = c.resolution;
    if (c.duration) restored.duration = c.duration;
    if (c.mode) restored.mode = c.mode;
    // Model değişince ayarlar varsayılana sıfırlanıyor; bu yüzden sonra uygula
    setTimeout(() => setModelSettings((prev) => ({ ...prev, ...restored })), 50);
  };

  const handleModelSelect = (model) => {
    setSelectedModel(model);
    setIsModelsModalOpen(false);
  };

  const updateSetting = (key, value) => {
    setModelSettings((prev) => ({ ...prev, [key]: value }));
  };

  return (
    <div className="h-full flex relative overflow-hidden">
      {/* Sol menü: geçmiş */}
      {sidebarOpen && (
        <div
          className="md:hidden absolute inset-0 z-20 bg-black/30"
          onClick={() => setSidebarOpen(false)}
        />
      )}
      <aside
        className={`${sidebarOpen ? "flex absolute inset-y-0 left-0 z-30" : "hidden"} md:flex md:static w-64 flex-shrink-0 flex-col bg-bg-card border-r border-divider/60`}
      >
        <div className="p-3 border-b border-divider/50">
          <button
            onClick={startNewGeneration}
            className="w-full flex items-center justify-center gap-2 px-3 py-2 rounded bg-primary text-white text-xs font-bold hover:bg-primary-hover transition-colors"
          >
            <FiPlus size={14} />
            <span>Yeni üretim</span>
          </button>
        </div>

        <div className="px-3 pt-3 pb-1 text-[10px] font-bold uppercase tracking-widest text-muted">
          Geçmiş
        </div>

        <div className="flex-1 overflow-y-auto custom-scrollbar px-2 pb-3 space-y-0.5">
          {!historyLoaded ? (
            <div className="flex justify-center py-6">
              <FiLoader className="w-4 h-4 animate-spin text-muted" />
            </div>
          ) : creations.length === 0 ? (
            <p className="px-2 py-4 text-[11px] text-muted leading-relaxed">
              Henüz üretim yok. Geçmişiniz burada görünecek.
            </p>
          ) : (
            creations.map((c) => {
              const active = c.id === selectedId;
              const running = ACTIVE_STATUSES.includes(c.status);
              return (
                <div
                  key={c.id}
                  onClick={() => selectCreation(c.id)}
                  className={`group flex items-center gap-2 px-2.5 py-2 rounded cursor-pointer transition-colors ${
                    active ? "bg-primary/10 text-foreground" : "text-secondary-text hover:bg-glass-hover"
                  }`}
                >
                  {running ? (
                    <FiLoader className="flex-shrink-0 animate-spin text-primary" size={13} />
                  ) : c.status === "failed" ? (
                    <FiAlertCircle className="flex-shrink-0 text-rose-500" size={13} />
                  ) : (
                    <FiVideo className="flex-shrink-0 text-muted" size={13} />
                  )}
                  <div className="min-w-0 flex-1">
                    <p className="text-xs font-medium truncate">{c.prompt || "Başlıksız"}</p>
                    <p className="text-[10px] text-muted truncate">
                      {new Date(c.createdAt).toLocaleDateString("tr-TR")}
                    </p>
                  </div>
                  <button
                    onClick={(e) => {
                      e.stopPropagation();
                      deleteCreation(c.id);
                    }}
                    title="Sil"
                    className="flex-shrink-0 opacity-0 group-hover:opacity-100 text-muted hover:text-rose-500 transition-opacity"
                  >
                    <FiTrash2 size={13} />
                  </button>
                </div>
              );
            })
          )}
        </div>
      </aside>

      <main className="flex-1 min-w-0 flex flex-col relative min-h-0">
        {/* Seçili üretim */}
        <div className="flex-1 overflow-y-auto custom-scrollbar">
          <button
            onClick={() => setSidebarOpen(true)}
            className="md:hidden absolute top-3 left-3 z-10 p-2 rounded bg-glass-bg border border-glass-border text-muted hover:text-foreground"
            aria-label="Geçmişi aç"
          >
            <FiMenu size={16} />
          </button>

          <div className="max-w-3xl mx-auto w-full px-4 py-6">
            {!selected ? (
              <div className="flex flex-col items-center justify-center text-center py-24 pointer-events-none">
                <p className="text-muted text-xs font-bold max-w-[260px] leading-relaxed">
                  Bir referans görseli yükleyin, prompt yazın ve gönderin. Eski bir üretimi tekrar görmek için soldaki menüden seçin.
                </p>
              </div>
            ) : (
              (() => {
                const c = selected;
                const model = MODELS.find((m) => m.id === c.modelId);
                const isActive = ACTIVE_STATUSES.includes(c.status);
                const inputs = Array.isArray(c.inputImages) ? c.inputImages : [];
                const ratio = c.aspectRatio && /^\d+:\d+$/.test(c.aspectRatio) ? c.aspectRatio.replace(":", " / ") : "9 / 16";
                const chips = [model?.name, c.aspectRatio, c.resolution, c.duration ? `${c.duration}s` : null, c.mode].filter(Boolean);
                return (
                  <div className="space-y-3">
                    <div className="flex justify-end">
                      <div className="max-w-[85%] rounded-lg bg-primary/10 border border-primary/20 px-4 py-3 space-y-2">
                        {inputs.length > 0 && (
                          <div className="flex flex-wrap gap-2">
                            {inputs.map((url, i) => (
                              <img key={i} src={url} alt={`Reference ${i + 1}`} className="w-12 h-12 rounded object-cover border border-glass-border" />
                            ))}
                          </div>
                        )}
                        <p className="text-xs font-medium text-foreground whitespace-pre-wrap break-words">{c.prompt}</p>
                        <div className="flex items-center justify-between gap-3">
                          <div className="flex flex-wrap gap-1">
                            {chips.map((chip, i) => (
                              <span key={i} className="px-2 py-0.5 rounded-full bg-glass-bg border border-glass-border text-[10px] font-semibold text-muted">
                                {chip}
                              </span>
                            ))}
                          </div>
                          <button
                            onClick={() => reuseCreation(c)}
                            title="Prompt ve ayarları yeniden kullan"
                            className="flex items-center gap-1 text-[10px] font-bold text-muted hover:text-foreground transition-colors"
                          >
                            <FiRotateCcw size={11} />
                            <span>Yeniden kullan</span>
                          </button>
                        </div>
                      </div>
                    </div>

                    <div className="flex justify-start">
                      <div
                        className="relative w-64 max-w-full max-h-[70vh] bg-glass-bg rounded border border-glass-border shadow-lg overflow-hidden flex items-center justify-center"
                        style={{ aspectRatio: ratio }}
                      >
                        {isActive ? (
                          <div className="flex flex-col items-center gap-3">
                            <div className="w-10 h-10 border-4 border-primary border-t-transparent rounded-full animate-spin" />
                            <span className="text-[10px] font-black text-muted uppercase tracking-[0.25em] animate-pulse">
                              Üretiliyor...
                            </span>
                          </div>
                        ) : c.status === "failed" ? (
                          <div className="flex flex-col items-center gap-3 p-6 text-center">
                            <FiAlertCircle className="text-rose-500 text-3xl" />
                            <div className="space-y-1">
                              <h3 className="text-xs font-bold text-foreground uppercase tracking-widest">Başarısız</h3>
                              <p className="text-[10px] text-muted break-words">{c.error || "Bilinmeyen bir hata oluştu."}</p>
                            </div>
                          </div>
                        ) : c.url ? (
                          <video
                            key={c.id}
                            src={c.url}
                            className="w-full h-full object-cover"
                            controls
                            playsInline
                            preload="metadata"
                          />
                        ) : (
                          <span className="text-[10px] text-muted">Video yok</span>
                        )}
                      </div>
                    </div>
                    <p className="text-[10px] text-muted/70 text-left">
                      {new Date(c.createdAt).toLocaleString("tr-TR")}
                    </p>
                  </div>
                );
              })()
            )}
          </div>
        </div>

        {/* Interaction Bar */}
        <div className="p-4 flex-shrink-0 flex flex-col items-center justify-center">
          <div className="w-full max-w-4xl bg-glass-bg rounded border border-glass-border shadow-2xl relative backdrop-blur-3xl">
            
            {/* Image Preview List */}
            <AnimatePresence>
              {uploadedImages.length > 0 && (
                <motion.div 
                  initial={{ opacity: 0, y: 10 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: 10 }}
                  className="flex items-center gap-3 p-4 border-b border-glass-border overflow-x-auto no-scrollbar"
                >
                  {uploadedImages.map((img, index) => (
                    <motion.div 
                      key={img.id}
                      layout
                      initial={{ scale: 0.8, opacity: 0 }}
                      animate={{ scale: 1, opacity: 1 }}
                      className="relative group flex-shrink-0"
                    >
                      <img 
                        src={img.preview} 
                        className={`w-8 h-8 rounded object-cover border border-glass-border shadow-sm transition-opacity ${img.status === 'uploading' ? 'opacity-40' : 'opacity-100'}`}
                        alt={`Upload ${index + 1}`}
                      />
                      {img.status === 'uploading' && (
                        <div className="absolute inset-0 flex items-center justify-center">
                          <FiLoader className="text-primary animate-spin text-sm" />
                        </div>
                      )}
                      <button 
                        onClick={() => removeImage(img.id)}
                        className="absolute inset-0 flex items-center justify-center bg-black/40 opacity-0 group-hover:opacity-100 transition-opacity rounded"
                      >
                        <FiTrash2 className="text-white text-xs" />
                      </button>
                    </motion.div>
                  ))}
                  
                  {uploadedImages.length < 7 && (
                    <button 
                      onClick={() => fileInputRef.current?.click()}
                      className="w-8 h-8 rounded border-2 border-dashed border-glass-border flex flex-col items-center justify-center text-muted hover:text-foreground hover:border-primary/50 transition-all group"
                    >
                      <FiPlus className="text-lg group-hover:scale-110 transition-transform" />
                    </button>
                  )}
                </motion.div>
              )}
            </AnimatePresence>

            <div className="p-4 flex items-center gap-2 pb-0">
              <button 
                onClick={() => fileInputRef.current?.click()}
                className="p-1.5 rounded hover:bg-glass-hover text-muted hover:text-foreground transition-colors"
                title="Görsel Yükle"
              >
                <FiImage size={20} className="text-sm" />
              </button>
              <textarea
                value={prompt}
                onChange={(e) => {
                  setPrompt(e.target.value);
                  e.target.style.height = 'auto';
                  e.target.style.height = e.target.scrollHeight + 'px';
                }}
                placeholder={selectedModel.name ? `${selectedModel.name} kullanılıyor... Prompt veya senaryo yazın...` : "Bir model seçin ve prompt yazın..."}
                className="w-full bg-transparent border-none outline-none text-xs font-medium text-foreground placeholder-muted resize-none max-h-[200px] overflow-y-auto no-scrollbar"
                rows={1}
              />
            </div>

            <input 
              type="file"
              ref={fileInputRef}
              onChange={handleImageUpload}
              multiple
              accept="image/*"
              className="hidden"
            />

            {/* Parameters & Model Selection Bar (Integrated) */}
            <div className="flex items-center justify-between px-4 py-3 bg-glass-bg border-t border-glass-border rounded-b">
              <div className="flex items-center gap-1">
                <button
                  onClick={() => setIsModelsModalOpen(true)}
                  className="flex items-center gap-2 px-3 py-1.5 rounded bg-glass-bg border border-glass-border hover:bg-glass-hover transition-colors group"
                >
                  <selectedModel.icon className="text-xs text-muted group-hover:text-foreground" />
                  <span className="text-xs font-medium text-foreground">
                    {selectedModel.name}
                  </span>
                </button>                

                <div className="w-px h-4 bg-glass-border mx-2" />

                {/* Dynamic Parameters */}
                <div className="flex items-center flex-wrap gap-2 max-w-[300px] md:max-w-none">
                  {selectedModel.params &&
                    Object.keys(selectedModel.params).map((key) => {
                      const param = selectedModel.params[key];
                      if (key === "duration" && param.min) {
                        return (
                          <RangeParameter
                            key={key}
                            label="Süre"
                            value={modelSettings[key]}
                            min={param.min}
                            max={param.max}
                            unit="s"
                            onChange={(val) => updateSetting(key, val)}
                          />
                        );
                      }
                      if (param.options && param.options.length > 1) {
                        return (
                          <CustomDropdown
                            key={key}
                            label={PARAM_LABELS[key] || key.replace("_", " ")}
                            value={modelSettings[key]}
                            options={param.options}
                            onChange={(val) => updateSetting(key, val)}
                          />
                        );
                      }
                      if (param.options && param.options.length === 1) {
                        return (
                          <div
                            key={key}
                            className="flex items-center gap-1.5 px-3 py-1"
                          >
                            <span className="text-xs font-medium text-muted capitalize">
                              {PARAM_LABELS[key] || key.replace("_", " ")}:
                            </span>
                            <span className="text-xs font-medium text-foreground">
                              {param.options[0]}
                            </span>
                          </div>
                        );
                      }
                      return null;
                    })}
                </div>
              </div>

              {/* Show credit cost */}
              <div className="flex items-center gap-1.5 px-3 py-1.5 bg-glass-bg border border-glass-border rounded-full mr-2">
                <FaCoins className="text-yellow-600 text-xs" />
                <span className="text-[10px] font-bold text-secondary-text">
                  Maliyet: {getRequiredCredits()}
                </span>
              </div>

              <button 
                onClick={handleGenerate}
                disabled={isGenerating || !prompt.trim()}
                className="w-10 h-10 rounded-full bg-primary text-white flex items-center justify-center shadow-lg shadow-primary/20 hover:bg-primary-hover transition-all disabled:opacity-50 disabled:cursor-not-allowed group relative overflow-hidden"
              >
                {isGenerating ? (
                  <FiLoader className="text-lg animate-spin" />
                ) : (
                  <FiArrowUp className="text-lg group-hover:-translate-y-1 group-hover:scale-110 transition-all" />
                )}
              </button>
            </div>
          </div>
        </div>

        {/* Models Modal */}
        <AnimatePresence>
          {isModelsModalOpen && (
            <div className="fixed inset-0 z-[1000] flex items-center justify-center p-4">
              <motion.div
                initial={{ opacity: 0 }}
                animate={{ opacity: 1 }}
                exit={{ opacity: 0 }}
                onClick={() => setIsModelsModalOpen(false)}
                className="absolute inset-0 bg-black/20 backdrop-blur-sm"
              />
              <motion.div
                initial={{ opacity: 0, scale: 0.95, y: 20 }}
                animate={{ opacity: 1, scale: 1, y: 0 }}
                exit={{ opacity: 0, scale: 0.95, y: 20 }}
                className="relative w-full max-w-5xl h-[80vh] bg-bg-card rounded shadow-2xl flex flex-col overflow-y-auto"
              >
                <div className="p-6 border-b border-divider/50 flex items-center gap-6">
                  <div className="relative flex-1">
                    <FiSearch className="absolute left-4 top-1/2 -translate-y-1/2 text-secondary-text" />
                    <input
                      type="text"
                      placeholder="Model ara..."
                      className="w-full pl-12 pr-4 py-2 bg-glass-bg border border-glass-border rounded text-xs font-bold outline-none focus:bg-bg-card focus:border-divider transition-all"
                    />
                  </div>
                  <button
                    onClick={() => setIsModelsModalOpen(false)}
                    className="p-2 hover:bg-glass-hover rounded-full transition-colors"
                  >
                    <FiX className="text-xl text-secondary-text" />
                  </button>
                </div>

                <div className="flex-1 p-6 custom-scrollbar">
                  <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-4 gap-4">
                    {MODELS.map((model) => (
                      <div
                        key={model.id}
                        onClick={() => handleModelSelect(model)}
                        className={`p-5 rounded border transition-all cursor-pointer space-y-4 group ${selectedModel.id === model.id ? "border-primary ring-1 ring-primary bg-bg-card-hover" : "border-divider/50 bg-bg-card hover:border-divider hover:shadow-md"}`}
                      >
                        <div className="flex items-center justify-between">
                          <div
                            className={`w-10 h-10 rounded flex items-center justify-center border border-divider/50 transition-all ${selectedModel.id === model.id ? "bg-primary text-white" : "bg-bg-card-hover text-secondary-text group-hover:bg-primary group-hover:text-white"}`}
                          >
                            <model.icon className="text-lg" />
                          </div>
                          <span
                            className={`px-2 py-0.5 rounded text-xs font-medium ${
                              model.type === "MODEL"
                                ? "bg-amber-100 text-amber-600"
                                : model.type === "TOOL"
                                  ? "bg-purple-100 text-purple-600"
                                  : "bg-emerald-100 text-emerald-600"
                            }`}
                          >
                            {model.type}
                          </span>
                        </div>
                        <div className="space-y-2">
                          <h4 className="text-xs font-medium text-primary-text">
                            {model.name}
                          </h4>
                          <p className="text-xs text-secondary-text font-bold leading-relaxed">
                            {model.description}
                          </p>
                        </div>
                        <div className="pt-2 flex items-center gap-2">
                          <span className="text-xs font-medium text-secondary-text/70">
                            {model.params
                              ? Object.keys(model.params).join(" • ")
                              : model.metadata}
                          </span>
                        </div>
                      </div>
                    ))}
                  </div>
                </div>
              </motion.div>
            </div>
          )}
        </AnimatePresence>
      </main>
    </div>
  );
}
