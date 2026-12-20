//! Optional vocabulary for manual completions. IDs are stored in settings.
//! The preview and the strip use the same spellings and order.

#[derive(serde::Serialize)]
pub struct Pack {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub entries: &'static [&'static str],
}

#[rustfmt::skip] // Keep related terms together.
pub const PACKS: &[Pack] = &[
    Pack {
        id: "underclass",
        name: "How to Escape the Permanent Underclass",
        description: "Startup, crypto and AI slang, plus group chat shortcuts.",
        entries: &[
            "AGI", "ASI", "SGI", "SSI", "NGMI", "WAGMI", "jippity", "e/acc", "doomer",
            "decel", "accelerationism", "singularity", "superintelligence", "alignment",
            "p(doom)", "takeoff", "FOOM", "scaling laws", "compute", "hyperscaler",
            "vibe coding", "vibe coder", "AI slop", "slop", "post-scarcity", "UBI",
            "founder mode", "indie hacker", "solopreneur", "bootstrapped",
            "stealth startup", "pre-seed", "seed round", "Series A", "cap table", "runway",
            "burn rate", "product-market fit", "PMF", "MVP", "MRR", "ARR", "SaaS", "B2B",
            "B2C", "VC", "YC", "Y Combinator", "acquihire", "liquidity event", "unicorn",
            "FOMO", "FUD", "HODL", "DYOR", "NFA", "IYKYK", "LFG", "ATH", "ROI", "DCA",
            "Bitcoin", "BTC", "Ethereum", "ETH", "Solana", "DeFi", "Web3", "stablecoin",
            "memecoin", "airdrop", "onchain", "tokenomics", "degen", "rekt", "rug pull",
            "diamond hands", "paper hands", "bagholder", "bullish", "bearish", "hopium",
            "copium", "brainrot", "doomscrolling", "goated", "delulu", "aura farming",
            "ratio", "ragebait", "engagement bait", "shitpost", "shitposting", "moots",
            "anon", "oomf", "TL", "RT", "QRT", "DMs", "PFP", "GM", "GN", "ser", "fren",
            "BTFD", "GMI", "ponzinomics", "exit liquidity",
            "rugged", "moonshot", "altcoin", "shitcoin", "sats", "stacking sats",
            "NFT", "DAO", "DEX", "CEX", "L1", "L2", "TVL", "FDV", "APY", "APR",
            "LP", "PoW", "PoS", "EVM", "zk", "zkSync", "airdrop farming",
            "maxi", "BTC maxi", "bullposting", "bearposting", "FUDster", "TradFi",
            "eacc", "effective accelerationism", "effective altruism", "EA",
            "doomerism", "AI safety", "AI alignment", "AI wrapper", "GPT wrapper",
            "wrapper", "slopware", "slopposting", "vibecode", "vibecoded", "vibecoding agent",
            "prompt jockey", "vibe check", "10x", "10x engineer",
            "founder led", "founder market fit", "stealth mode", "ramen profitable",
            "default alive", "default dead", "blitzscaling", "pivot",
            "dogfooding", "grindset", "hustle culture", "hacker house",
            "FAANG", "MAANG", "TC", "RSU", "RSUs", "IPO", "RTO", "WFH", "PTO", "LOA",
            "ACV", "LTV", "CAC", "ARPU", "NRR", "GMV", "ARR per employee", "DAU", "MAU",
            "TAM", "SAM", "SOM", "ICP", "GTM", "PLG", "B2B SaaS", "DTC", "SAFE", "LPs",
            "KPI", "OKR", "OKRs", "NPS", "MoM", "YoY", "QoQ", "TIL", "TLDR", "ELI5",
            "IIRC", "AFAICT", "FWIW", "YMMV", "ICYMI", "FML", "SMH", "frfr", "ngl", "idk", "idc",
            "tbh", "TBF", "btw", "lmk", "IMO", "IMHO", "rn",
            "irl", "ik", "ikr", "yk", "iydm", "wym", "wyd", "wdym", "hbu", "wbu", "wya", "nvm",
            "nm", "mb", "smth", "abt", "obv", "probs", "lowkey", "highkey", "sus", "bruh", "bro",
            "srsly", "ffs", "omg", "omw", "brb", "bbl", "afk", "ty",
            "tysm", "tyvm", "thx", "pls", "plz", "np", "dw", "yw", "gg", "ggs", "ggwp", "glhf",
            "lol", "lmao", "lmfao", "rofl", "rip", "istg", "jk", "ofc", "af", "iykwim",
        ],
    },
    Pack {
        id: "chat",
        name: "My Thumbs Are on Strike",
        description: "Everyday texting, quick replies and group chat slang.",
        entries: &[
            "tbf", "tbh", "wth", "wtf", "tf", "tbqh", "tbch", "tbvh", "tbr", "tbt", "tba", "tbd",
            "ngl", "icl", "fwiw", "imo", "imho", "afaik", "afaict", "afaic", "afaics", "iirc",
            "ianal", "ymmv", "icymi", "fyi", "psa", "til", "tldr", "tl;dr", "eli5", "cmv", "ftr",
            "jsyk", "jic", "iydm", "iykyk", "iykwim", "ykwim", "ykwis", "yk", "ykw", "ygm",
            "yfm",
            "idk", "idc", "idm", "idek", "idrk", "idrc", "idts", "idgi", "idr", "idky", "idgaf",
            "idfk", "idfc", "ik", "ikr", "ikwym", "ikyk", "ilyk", "dk", "dw", "dwai",
            "wdym", "wym", "wyd", "wydtn", "wydrn", "wydt", "wyu2", "wyw", "wya", "wbu", "hbu",
            "hru", "hyd", "hyb", "hby", "wys", "wsg", "sup", "nm", "nmu", "wtw", "wtv", "wtvr",
            "brb", "bbl", "bbs", "bbiab", "bbiaf", "afk", "gtg", "g2g", "g2b", "g2k", "g2s",
            "gn", "gnite", "gm", "hmu", "hml", "lmk", "omw", "otw", "otwh", "eta", "eod",
            "asap", "rn", "atm", "irl", "ootd", "ooo", "oos", "nvm", "nvrm", "ttyl", "ttyt",
            "ttfn", "ttys", "ttul", "ttytm", "tmr", "tmrw", "tmo", "tdy", "yday", "ytd", "l8r",
            "cya", "cu", "tc", "gl", "hf", "glhf", "gg", "ggs", "ggwp", "wp", "nt", "gz",
            "grats", "gratz", "glty",
            "ty", "tysm", "tyvm", "thx", "thnx", "tnx", "tyty", "tyia", "tia", "np", "nps", "nw",
            "yw", "yvw", "mb", "myb", "sry", "srry", "soz", "pls", "plz",
            "ily", "ilysm", "ilyt", "ily2", "ilu", "imy", "imysm", "imu", "hbd", "hny",
            "hth", "xoxo", "xx", "xox", "bff", "bffs", "bbg", "bae", "ly", "ly2", "luv", "luvya",
            "loml",
            "lol", "lolz", "lols", "lul", "lmao", "lmfao",
            "rofl", "roflmao", "ijbol", "omg", "omfg", "istg", "stg", "smh", "smfh",
            "ffs", "fml", "jfc", "wtaf", "tfw", "mfw", "mrw", "btw", "bfr", "bffr", "fr", "frfr",
            "ong", "rly", "rlly", "srs", "srsly", "jk", "jkjk", "jks", "nty", "kthx", "kthxbye",
            "kk", "alr", "aight", "ight", "bet", "fs", "fsr", "fsfs", "nbd", "ofc", "obv",
            "obvi", "probs", "prolly", "prbly", "def", "defo",
            "abt", "smth", "smtg", "sth", "smn", "sb", "sumn", "som1", "ppl", "ppls", "msg",
            "msgs", "dm", "dms", "pm", "pms", "gc", "gcs", "ss", "pic", "pics", "vid", "vids",
            "vc", "vcs", "bday", "txt", "txts", "pov", "otp", "rt", "qrt", "pfp", "acc", "alt",
            "tw", "cw", "nsfw", "sfw", "oomf", "oomfs", "moots", "fyp", "grwm", "ama", "tmi",
            "bts", "fb", "ig", "yt", "dc", "tt", "dp",
            "tho", "thru", "cuz", "cos", "bc", "bcz", "bcs", "bcuz", "w/e", "w/o", "s/o", "b/c",
            "fomo", "fym", "gtfo", "gtfoh", "stfu", "af", "asf", "asl", "icb", "nfw", "bruh",
            "bruv", "fam", "bestie", "lowkey", "highkey", "lowk", "highk", "sus", "delulu",
            "rizz",
            "2day", "2nite", "2moro", "2morrow", "2mrw", "b4", "b4n", "b4u", "gr8", "m8", "w8",
            "4u", "u2", "ur", "urs", "o7", "143", "24/7", "n/a", "brt", "btdt", "dnd", "tgif",
            "tysfm", "naur",
        ],
    },
    Pack {
        id: "agi",
        name: "AGI Starter Pack",
        description: "AI models, coding assistants, labs and machine learning terms.",
        entries: &[
            "Claude", "Codex", "ChatGPT", "GPT", "Claude Code", "jippity", "Greptile",
            "Cursor", "Grok", "Grok Bot", "Grok Build", "agy", "Antigravity", "T3 Code",
            "Gemini", "DeepSeek", "Kimi", "MiniMax", "Qwen", "OpenAI", "Anthropic", "xAI",
            "Google DeepMind", "Google AI Studio", "Gemini CLI", "NotebookLM", "Gemma",
            "Astra", "Sol", "Luna", "Terra", "Haiku", "Opus", "Sonnet", "Fable", "Mythos",
            "GPT Astra", "GPT Sol", "GPT Luna", "GPT Terra", "Claude Haiku", "Claude Opus",
            "Claude Sonnet", "Claude Fable", "Claude Mythos", "Gemini Pro", "Gemini Flash",
            "DeepSeek V3", "DeepSeek R1", "Kimi K2", "Qwen Coder", "o1", "o3", "o4-mini",
            "Codex CLI", "T3 Chat", "GitHub Copilot", "Copilot",
            "Windsurf", "OpenCode", "Aider", "Cline", "Devin", "Replit", "Lovable",
            "Perplexity", "Mistral", "Le Chat", "Llama", "Meta AI", "Moonshot AI", "GLM",
            "Cohere", "Hugging Face", "Ollama", "OpenRouter", "LM Studio", "vLLM",
            "llama.cpp", "LangChain", "LangGraph", "PyTorch", "TensorFlow", "JAX", "CUDA",
            "NVIDIA", "GPU", "TPU", "Whisper", "Sora", "Midjourney", "Stable Diffusion",
            "ElevenLabs", "AGI", "ASI", "AI", "ML", "LLM", "LLMs", "VLM", "SLM", "NLP",
            "RAG", "MCP", "Model Context Protocol", "RLHF", "SFT", "LoRA", "MoE", "KV cache",
            "large language model", "machine learning", "deep learning", "neural network",
            "transformer", "diffusion model", "multimodal", "mixture of experts", "embedding",
            "embeddings", "tokenizer", "tokenization", "context window", "context length",
            "system prompt", "prompt engineering", "prompt caching", "few-shot", "zero-shot",
            "fine-tuning", "pretraining", "post-training", "inference", "quantization",
            "distillation", "backpropagation", "gradient descent", "reinforcement learning",
            "hallucination", "reasoning model", "evals", "agentic", "subagent", "tool calling",
            "function calling", "structured outputs", "vibe coding", "text-to-speech", "TTS",
            "ASR", "STT", "T2I", "I2I", "T2V", "I2V", "VLA", "MLLM", "VLMs", "LLM API",
            "LLMOps", "MLOps", "NLU", "NLG", "OCR", "NER", "NMT", "CV", "GAN",
            "CNN", "RNN", "LSTM", "MLP", "VAE", "ViT", "DiT", "CLIP", "BERT", "ResNet",
            "QLoRA", "PEFT", "RL", "IL", "RLVR", "RLAIF", "DPO", "PPO", "GRPO", "CoT",
            "chain of thought", "ToT", "ICL", "CoT traces",
            "MMLU", "GPQA", "GSM8K", "AIME", "HumanEval", "SWE-bench", "SWE-bench Verified",
            "Terminal-Bench", "HLE", "ARC-AGI", "pass@1", "SOTA", "OOD", "KL divergence",
            "BPE", "EOS", "BOS", "FIM", "RoPE", "MHA", "MQA", "GQA", "MLA", "FFN",
            "FlashAttention", "KV", "prefill", "decode", "speculative decoding", "logits",
            "logprobs", "temp", "top-k", "top-p", "multiturn", "multi-agent", "agent loop",
            "tool call", "tool use", "MCP server", "MCP client", "A2A", "ACP", "BYOK",
            "context engineering", "context rot", "context compaction", "context switching",
            "token budget", "token burn", "rate limit", "prompt cache", "cache hit", "cache miss",
            "thinking tokens", "reasoning effort", "extended thinking", "one-shot", "one-shotting",
            "YOLO mode", "plan mode", "agent mode", "human feedback", "HITL", "guardrails",
            "sycophancy", "hallucinate", "hallucinating", "vibes", "vibe evals", "scaffolding",
            "pretrain", "finetune", "finetuning", "checkpoint", "weights", "open weights",
            "base model", "instruct", "instruct model", "frontier model", "dense model",
            "small language model", "world model", "diffusion", "reranker", "vector embeddings",
            "quant", "quants", "dequant", "GGUF", "GGML", "GPTQ", "AWQ", "safetensors",
            "FP32", "FP16", "BF16", "FP8", "FP4", "INT8", "INT4", "Q4_K_M", "VRAM", "HBM",
            "OOM", "OOMing", "OOMs", "FLOPs", "TFLOPS", "TTFT", "TPOT", "TPS", "TPM", "RPM",
            "NVLink", "NCCL", "ROCm", "Metal", "MLX", "ONNX", "TensorRT", "Triton", "SGLang",
            "llama.cpp server", "LocalLLaMA", "Open WebUI", "HF", "Transformers", "Diffusers",
            "ComfyUI", "SDXL", "LoRA weights", "FLUX", "Veo", "Imagen", "Suno",
            "ChatGPT Pro", "ChatGPT Plus", "GPT-4o", "GPT-5", "Claude Max", "Claude Desktop",
            "Claude API", "Claude Code SDK", "Codex app", "Codex SDK", "OpenAI API", "Responses API",
            "Agents SDK", "OpenAI Codex", "OpenAI Whisper", "Whisper Tiny", "Whistle", "Cactus",
            "OpenClaw", "OpenHands", "Goose", "Amp", "Roo Code", "Kilo Code", "Continue",
            "CodeRabbit", "Tabnine", "Zed AI", "Copilot Chat", "Copilot CLI", "LlamaIndex",
            "LiteLLM", "Groq", "Cerebras", "Together AI", "Replicate", "Modal", "RunPod",
            "Bedrock", "Vertex AI", "Azure OpenAI", "H100", "H200", "B200", "A100", "DGX",
        ],
    },
    Pack {
        id: "dev",
        name: "It Works on My Machine",
        description: "Programming languages, editors, libraries and everyday developer tools.",
        entries: &[
            "GitHub", "Git", "GitLab", "Bitbucket", "pull request", "PR", "merge conflict",
            "rebase", "cherry-pick", "worktree", "monorepo", "submodule", "README", "Markdown",
            "changelog", "diff", "code review", "refactor", "hotfix", "bugfix", "regression",
            "TypeScript", "JavaScript", "Python", "Rust", "Go", "Golang", "Java", "Kotlin",
            "Swift", "Dart", "Ruby", "PHP", "Lua", "Zig", "C++", "C#", "Objective-C", "Scala",
            "Haskell", "Elixir", "Erlang", "OCaml", "Clojure", "Julia", "Perl", "WebAssembly",
            "Wasm", "HTML", "CSS", "JSX", "TSX", "JSON", "XML", "TOML", "YAML", "CSV",
            "React", "React Native", "Next.js", "Vue", "Nuxt", "Svelte", "SvelteKit", "Angular",
            "Astro", "Tailwind CSS", "Vite", "webpack", "Node.js", "Bun", "Deno", "Express",
            "Django", "Flask", "FastAPI", "Ruby on Rails", "Spring Boot", "Flutter", "SwiftUI",
            "Jetpack Compose", "Android", "Android Studio", "iOS", "macOS", "Linux", "Windows",
            "VS Code", "Visual Studio", "IntelliJ IDEA", "JetBrains", "Xcode", "Vim", "Neovim",
            "Emacs", "Zed", "IDE", "LSP", "CLI", "SDK", "API", "REST", "GraphQL", "gRPC",
            "OpenAPI", "WebSocket", "HTTP", "HTTPS", "URL", "URI", "OAuth", "JWT", "UTF-8",
            "Unicode", "regex", "npm", "npx", "pnpm", "Yarn", "pip", "PyPI", "uv", "Cargo",
            "rustc", "rustfmt", "Clippy", "Gradle", "Maven", "JDK", "JVM", "JNI", "LLVM",
            "CMake", "Makefile", "ESLint", "Prettier", "pytest", "Jest", "Vitest", "Playwright",
            "unit test", "integration test", "stack trace", "breakpoint", "debugger", "linter",
            "compiler", "runtime", "bytecode", "lockfile", "dependency", "localhost", "frontend",
            "backend", "middleware", "async", "await", "callback", "coroutine", "mutex", "enum",
            "struct", "boolean", "nullable", "generics", "iterator", "recursion", "serialization",
            "LGTM", "SGTM", "PTAL", "ACK", "NACK", "WIP", "RFC", "RFD",
            "PRs", "MR", "MRs", "CL", "CR", "GH", "GH CLI", "GHA", "OSS", "FOSS", "FLOSS",
            "nit", "nits", "nitpick", "nitpicking", "bikeshed", "bikeshedding", "rubber duck",
            "rubber ducking", "yak shaving", "scope creep", "footgun", "spaghetti code",
            "tech debt", "bit rot", "bloatware", "boilerplate", "glue code", "flaky", "flake",
            "heisenbug", "off by one", "unblock",
            "repro", "minimal repro", "MRE", "PoC", "TIL", "YMMV", "AFAIK", "RTFM", "WONTFIX",
            "TODO", "FIXME", "HACK", "HACKING", "TBD", "TBF", "EOD", "ETA", "FTR", "IMO", "IMHO",
            "KISS", "DRY", "YAGNI", "SOLID", "OOP", "FP", "DDD", "TDD", "BDD", "DX", "UX",
            "UI", "SWE", "SDE", "IC", "EM", "PM", "QA", "SDLC", "ADR", "SemVer", "LTS",
            "deps", "devDeps", "devDependencies", "upstream", "downstream", "fork", "squash",
            "squash merge", "fast forward", "bisect", "git blame", "git stash", "git diff",
            "git push", "git pull", "git fetch", "git checkout", "git rebase", "git cherry-pick",
            "repo", "repos", "dotfiles", "dotnet", "stdlib", "impl", "func", "args", "kwargs",
            "params", "const", "var", "bool", "int", "str", "NULL", "NaN", "undefined", "noop",
            "env", "env vars", "stdin", "stdout", "stderr", "argv", "eval", "REPL", "AST",
            "ABI", "FFI", "IPC", "RPC", "JIT", "AOT", "GC", "OOM", "UB", "RAII", "SIMD",
            "WASI", "JS", "TS", "TSConfig", "ESM", "CJS", "ES6", "JSR", "DOM", "SSR",
            "SSG", "ISR", "CSR", "RSC", "SPA", "PWA", "HMR", "a11y", "i18n", "l10n", "b64",
            "E2E", "e2e tests", "devtools", "DevTools Protocol", "CDP", "CORS", "CSP",
            "SSE", "WebRTC", "WebGPU", "WebGL", "REST API", "APIs", "SDKs", "CLI tool",
            "TUI", "GUI", "TTY", "POSIX", "WSL", "Nix", "nixpkgs", "mise", "nvm", "venv",
            "virtualenv", "pyenv", "rustup", "rust-analyzer", "nvim", "tmux",
            "ripgrep", "fzf", "jq", "adb", "APK", "AAB", "NDK", "AGP", "AOSP", "ANR", "logcat",
            "Gradle Kotlin DSL", "KMP", "Kotlin Multiplatform", "XCTest", "Xcode Cloud", "SwiftPM",
            "Tokio", "axum", "serde", "WebKit", "Chromium", "Electron", "Tauri", "Expo", "Babel",
            "esbuild", "Rollup", "Turbopack", "Turborepo", "Biome", "Tailwind", "shadcn", "Zod",
        ],
    },
    Pack {
        id: "infra",
        name: "Just One More YAML File",
        description: "Kubernetes, homelabs, cloud services and on-call shorthand.",
        entries: &[
            "k3s", "k8s", "Talos", "Talos Linux", "talosctl", "Sidero", "Omni", "k3d", "k0s",
            "talosconfig", "talhelper", "Talos API", "Talos OS", "Sidero Labs", "Sidero Omni",
            "k9s", "MicroK8s", "RKE2", "Rancher", "OpenShift", "OKD", "kind", "k8s cluster",
            "Kubernetes", "kubectl", "kube", "kubeadm", "kubelet", "kubeconfig", "kubectx", "kubens",
            "kube-apiserver", "kube-proxy", "kube-system", "kube-state-metrics", "KubeVirt",
            "KubeCon", "KubeSphere", "Krew", "kOps", "kubeseal", "kubetail", "stern", "Lens",
            "control plane", "worker node", "node pool", "cluster", "homelab", "homelabbing",
            "self-hosted", "self-hosting", "bare metal", "home server", "Home Assistant",
            "Jellyfin", "Plex", "Immich", "Nextcloud", "Portainer", "PiKVM", "Homarr", "Grafana Alloy",
            "YAML", "Docker", "Dockerfile", "Docker Compose", "Kubernetes cluster",
            "Helm", "Kustomize", "minikube", "Podman", "containerd", "OCI", "ConfigMap",
            "StatefulSet", "DaemonSet", "Ingress", "namespace", "sidecar", "init container",
            "service mesh", "Istio", "Envoy", "Terraform", "OpenTofu", "Pulumi", "Ansible",
            "Packer", "Vagrant", "Vault", "Consul", "Nomad", "IaC", "infrastructure as code",
            "AWS", "Amazon Web Services", "EC2", "S3", "EKS", "ECS", "IAM", "VPC", "Lambda",
            "CloudFormation", "CloudFront", "Route 53", "Google Cloud", "GCP", "GKE", "Cloud Run",
            "Azure", "AKS", "DigitalOcean", "Hetzner", "Cloudflare", "Vercel", "Netlify", "Fly.io",
            "CI", "CD", "CI/CD", "GitHub Actions", "GitLab CI", "Jenkins", "CircleCI", "Buildkite",
            "Argo CD", "GitOps", "DevOps", "DevSecOps", "SRE", "SLA", "SLO", "SLI", "on-call",
            "runbook", "postmortem", "rollback", "rollout", "canary deployment", "autoscaling",
            "load balancer", "reverse proxy", "health check", "failover", "uptime", "observability",
            "Prometheus", "Grafana", "Loki", "OpenTelemetry", "OTel", "Datadog", "Sentry",
            "PagerDuty", "Jaeger", "Kibana", "NGINX", "Caddy", "Traefik", "HAProxy", "CDN",
            "DNS", "DHCP", "HTTP", "HTTPS", "TLS", "TCP", "UDP", "IPv4", "IPv6", "VPN",
            "SSH", "VPS", "VM", "Linux", "Ubuntu", "Debian", "Fedora", "Alpine Linux", "NixOS",
            "systemd", "systemctl", "journalctl", "cron", "crontab", "Bash", "Zsh", "tmux",
            "k8s operator", "kubectl get", "kubectl logs", "kubectl apply", "kubectl describe",
            "kubectl exec", "kubectl rollout", "kubectl top", "kubectl edit", "kubectl config",
            "pods", "pod", "deployment", "deploy", "deploys", "ReplicaSet", "CronJob", "Job",
            "ServiceAccount", "ClusterRole", "RoleBinding", "Secret", "Service", "EndpointSlice",
            "NetworkPolicy", "StorageClass", "PersistentVolume", "PersistentVolumeClaim",
            "ClusterIP", "NodePort", "ExternalName", "Gateway API", "IngressClass",
            "YML", "CNCF", "k8s API", "API server", "CRD", "CRDs", "CR", "RBAC", "CNI", "CSI",
            "CRI", "CAPI", "HPA", "VPA", "PDB", "PV", "PVC", "PVCs", "SC", "SA", "SVC", "NS",
            "STS", "DS", "RS", "CM", "KEDA", "Karpenter", "KubeletConfig", "taints", "tolerations",
            "affinity", "anti-affinity", "nodeSelector", "liveness probe", "readiness probe",
            "drain", "cordon", "uncordon", "eviction", "OOMKilled", "CrashLoopBackOff",
            "ImagePullBackOff", "ErrImagePull", "Pending", "NotReady", "CrashLoop", "crashlooping",
            "helm chart", "Helmfile", "values.yaml", "FluxCD", "Argo Workflows",
            "Argo Rollouts", "Crossplane", "Tekton", "cert-manager", "ExternalDNS", "CoreDNS",
            "MetalLB", "Cilium", "Hubble", "Calico", "Flannel", "Canal", "Multus", "eBPF",
            "BPF", "IPVS", "iptables", "nftables", "Linkerd", "Kong", "Longhorn", "Rook", "Ceph",
            "etcd", "Velero", "Harbor", "GHCR", "ECR", "ACR", "GCR", "Docker Hub", "BuildKit",
            "buildx", "runc", "crictl", "nerdctl", "LXC", "LXD", "Incus", "Proxmox", "PVE",
            "KVM", "QEMU", "VMware", "ESXi", "LVM", "ZFS", "zpool", "Btrfs", "ext4", "RAID",
            "NAS", "SAN", "NFS", "SMB", "iSCSI", "TrueNAS", "Unraid", "NVMe", "UPS", "IPMI",
            "Pi-hole", "Raspberry Pi", "OPNsense", "pfSense", "OpenWrt", "UniFi", "MikroTik",
            "Tailscale", "tailnet", "Headscale", "WireGuard", "OpenVPN", "ZeroTier", "Cloudflared",
            "Cloudflare Tunnel", "Cloudflare Workers", "Cloudflare R2", "R2", "Caddyfile",
            "IPv4 CIDR", "IP", "CIDR", "subnet", "VLAN", "VXLAN", "VNet", "LAN", "WAN", "NAT",
            "CGNAT", "SNAT", "DNAT", "ARP", "BGP", "ASN", "MTU", "NIC", "MAC", "ICMP", "QUIC",
            "mTLS", "SSL", "PKI", "ACME", "CA", "DNSSEC", "CNAME", "AAAA", "FQDN", "DoH", "TTL",
            "NTP", "SMTP", "MX", "SPF", "DKIM", "DMARC", "SSO", "OIDC", "IdP", "LDAP", "SAML",
            "MFA", "KMS", "AWS CLI", "ALB", "NLB", "ELB", "ASG", "EC2 instance", "EBS",
            "EFS", "AMI", "Fargate", "SQS", "SNS", "S3 bucket", "CloudWatch", "AWS CDK", "CDK",
            "GCE", "GCS", "GKE Autopilot", "Fly Machines", "VPC peering", "TF",
            "tfvars", "tfstate", "Terragrunt", "tfplan", "playbook", "Ansible Vault", "PaaS",
            "IaaS", "FaaS", "SaaS", "multi-cloud", "multi-tenant", "multi-region", "AZ", "HA",
            "DR", "RPO", "RTO", "SPOF", "blue-green", "zero downtime", "prod", "nonprod",
            "staging", "homelab cluster", "preprod", "canary", "dogfood", "deploy freeze",
            "config drift", "infra", "ops", "sysadmin", "platform engineering",
            "FinOps", "GitHub runner", "self-hosted runner", "pipeline", "backfill", "backoff",
            "o11y", "APM", "RUM", "MTTR", "MTTD", "MTBF", "RCA", "SEV1", "SEV2", "P0", "P1",
            "P2", "outage", "incident", "pager", "paged", "alert fatigue", "error budget",
            "blast radius", "toil", "flapping", "noisy neighbor", "thundering herd", "brownout",
            "p50", "p95", "p99", "p999", "QPS", "RPS", "TPS", "latency", "tail latency",
            "PromQL", "LogQL", "Alertmanager", "Tempo", "Thanos", "VictoriaMetrics", "metrics",
            "traces", "spans", "ELK", "EFK", "Fluent Bit", "Fluentd", "Splunk", "New Relic",
        ],
    },
    Pack {
        id: "db",
        name: "We Have Postgres at Home",
        description: "Databases, SQL, query planning, replication and storage.",
        entries: &[
            "Postgres", "PostgreSQL", "SQLite", "MySQL", "MariaDB", "DuckDB", "Redis", "Valkey",
            "MongoDB", "DynamoDB", "CockroachDB", "ClickHouse", "Cassandra", "ScyllaDB", "Neo4j",
            "SQL Server", "Oracle Database", "BigQuery", "Snowflake", "Redshift", "Databricks",
            "Elasticsearch", "OpenSearch", "RocksDB", "LevelDB", "etcd", "InfluxDB", "TimescaleDB",
            "Supabase", "Neon", "PlanetScale", "Turso", "Firebase", "Firestore", "Amazon RDS",
            "Aurora", "PostGIS", "pgvector", "pgAdmin", "PgBouncer", "psql", "pg_dump", "DBeaver",
            "Prisma", "Drizzle", "SQLAlchemy", "Hibernate", "ORM", "JDBC", "ODBC", "SQL", "NoSQL",
            "DDL", "DML", "CRUD", "CTE", "UUID", "JSONB", "VARCHAR", "BIGINT", "TIMESTAMP",
            "SELECT", "INSERT", "UPDATE", "DELETE", "UPSERT", "RETURNING", "WHERE", "GROUP BY",
            "ORDER BY", "HAVING", "DISTINCT", "JOIN", "LEFT JOIN", "INNER JOIN", "OUTER JOIN",
            "UNION ALL", "CREATE TABLE", "ALTER TABLE", "ON CONFLICT", "EXPLAIN ANALYZE",
            "primary key", "foreign key", "unique index", "composite index", "partial index",
            "B-tree", "index scan", "sequential scan", "query plan", "query planner", "subquery",
            "materialized view", "stored procedure", "schema", "migration", "normalization",
            "denormalization", "transaction", "ACID", "MVCC", "isolation level", "deadlock",
            "row lock", "rollback", "savepoint", "WAL", "write-ahead log", "replication",
            "read replica", "sharding", "partitioning", "connection pool", "autovacuum",
            "full-text search", "vector database", "time series", "data warehouse", "data lake",
            "ETL", "ELT", "OLTP", "OLAP", "Parquet", "Apache Arrow", "Apache Spark", "Kafka",
            "DB", "DBs", "DBA", "DBMS", "RDBMS", "PG", "Pgpool", "pgcli",
            "pg_restore", "pg_stat_activity", "pg_stat_statements", "pg_trgm", "pg_cron",
            "pgBackRest", "Patroni", "Citus", "PostgREST", "Postico", "DataGrip", "TablePlus",
            "libpq", "libSQL", "SQLx", "sqlc", "Diesel", "TypeORM", "Sequelize", "Knex", "Kysely",
            "Alembic", "Flyway", "Liquibase", "InnoDB", "Percona", "Vitess", "TiDB", "YugabyteDB",
            "FoundationDB", "Firebolt", "KeyDB", "Memcached", "Mongo", "CouchDB", "Couchbase",
            "Chroma", "Pinecone", "Qdrant", "Milvus", "Weaviate", "FAISS", "LanceDB",
            "PK", "FK", "PKs", "FKs", "PK constraint", "DCL", "TCL", "DQL", "ERD",
            "ORMs", "N+1", "N+1 query", "CRUD app", "UUIDv4", "UUIDv7", "ULID", "GUID", "CUID",
            "int", "INT4", "INT8", "SERIAL", "BIGSERIAL", "TEXT", "BLOB", "CLOB", "JSON",
            "TEXT search", "TIMESTAMPTZ", "NOT NULL", "NULL", "COALESCE", "EXISTS", "LIMIT",
            "OFFSET", "UNION", "RIGHT JOIN", "CROSS JOIN", "LEFT OUTER JOIN", "LATERAL",
            "WITH RECURSIVE", "PARTITION BY", "ROW_NUMBER", "window function", "aggregate",
            "EXPLAIN", "VACUUM", "VACUUM ANALYZE", "ANALYZE", "REINDEX", "TRUNCATE", "CASCADE",
            "GRANT", "REVOKE", "COMMIT", "BEGIN", "MERGE", "COPY", "DROP TABLE",
            "ALTER COLUMN", "ADD COLUMN", "IF EXISTS", "IF NOT EXISTS", "CREATE INDEX",
            "GIN", "GiST", "BRIN", "HNSW", "IVFFlat", "ANN", "KNN", "FTS", "LSM", "SSTable",
            "memtable", "compaction", "seq scan", "index seek", "bitmap scan", "covering index",
            "nested loop", "hash join", "merge join", "slow query", "full table scan", "cardinality",
            "selectivity", "fanout", "query cache", "cache hit", "cache miss", "hot key", "hot shard",
            "connection pooling", "pooler", "pool size", "connection string", "DSN", "RLS", "2PC",
            "CDC", "PITR", "LSN", "WAL-G", "WAL archiving", "binlog", "read only", "read path",
            "write path", "read your writes", "write amplification", "eventual consistency", "quorum",
            "leader election", "failback", "replica lag", "replication lag", "split brain", "failover",
            "replication slot", "logical replication", "point-in-time recovery", "dump", "restore",
            "backfill", "soft delete", "hard delete", "dirty read", "phantom read",
            "lock contention", "row level security", "bloat", "TTL", "LRU", "LFU", "KV",
            "KV store", "keyspace", "hash slot", "sorted set", "pubsub", "Redis Cluster", "Streams",
            "SCD", "SCD2", "dbt", "DAG", "DWH", "BI", "BI tool", "BI dashboard", "OLAP cube",
            "lakehouse", "Delta Lake", "Iceberg", "Apache Flink", "Airflow", "Debezium", "Avro",
            "Kafka Streams", "Kafka Connect", "Redpanda", "RabbitMQ", "NATS", "MinIO", "S3",
        ],
    },
];

/// Rank saved IDs once, keeping the catalogue order for new or unranked packs.
pub fn ordered(priority: &[String]) -> Vec<&'static Pack> {
    let mut packs: Vec<_> = PACKS.iter().collect();
    packs.sort_by_key(|pack| {
        priority
            .iter()
            .position(|id| id == pack.id)
            .unwrap_or(usize::MAX)
    });
    packs
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Match {
    Literal,
    Compact,
    Ending,
    Prefix,
}

struct Hit {
    term: &'static str,
    source: &'static str,
    kind: Match,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Spelling {
    #[default]
    Absent,
    CaseVariant,
    AsTyped,
}

#[derive(Default)]
pub(crate) struct Matches {
    terms: Vec<Hit>,
    pub(crate) spelling: Spelling,
    chat: Option<&'static Pack>,
}

/// A mark like the hyphen in kube-proxy ends composition. Let people keep
/// narrowing the choices with just letters and digits. A literal spelling
/// beats a compact one (eacc before e/acc), then come prefixes in pack order.
fn ranked(enabled: &[String], prefix: &str, previous: &[String]) -> Matches {
    let mut matches = Matches::default();
    if prefix.is_empty() || (prefix.len() < 2 && previous.is_empty()) {
        return matches;
    }
    let found = &mut matches.terms;
    let mut literal = 0;
    let mut compact = 0;
    for pack in enabled
        .iter()
        .filter_map(|id| PACKS.iter().find(|pack| pack.id == id))
    {
        if pack.id == "chat" {
            matches.chat = Some(pack);
        }
        // A phrase ending competes at its pack's priority. Within the
        // same pack and rank, prefer the longest matching context.
        let endings = previous.iter().rev().flat_map(|lead| {
            pack.entries.iter().filter_map(move |phrase| {
                if !phrase.as_bytes()[0].eq_ignore_ascii_case(&lead.as_bytes()[0]) {
                    return None;
                }
                let (head, end) = phrase.split_at_checked(lead.len())?;
                (!end.is_empty() && head.eq_ignore_ascii_case(lead)).then_some(end)
            })
        });
        let direct = if prefix.len() >= 2 { pack.entries } else { &[] };
        let options = endings
            .map(|s| (s, Match::Ending))
            .chain(direct.iter().map(|&s| (s, Match::Prefix)));
        for (entry, kind) in options {
            if !entry.as_bytes()[0].eq_ignore_ascii_case(&prefix.as_bytes()[0]) {
                continue;
            }
            let hit = |kind| Hit {
                term: entry,
                source: pack.id,
                kind,
            };
            if entry.eq_ignore_ascii_case(prefix) {
                if entry == prefix
                    || !entry.bytes().any(|b| b.is_ascii_uppercase())
                    || !prefix.bytes().any(|b| b.is_ascii_lowercase())
                {
                    matches.spelling = Spelling::AsTyped;
                } else if matches.spelling == Spelling::Absent {
                    matches.spelling = Spelling::CaseVariant;
                }
                if literal == 0 {
                    found.insert(0, hit(Match::Literal));
                    literal = 1;
                }
                continue;
            }
            // These names leave only one letter when the marks are omitted.
            let key = match entry {
                "C++" => "cpp",
                "C#" => "csharp",
                _ => entry,
            };
            let mut rest = key.bytes().skip(1);
            let starts_with = prefix.bytes().skip(1).all(|b| {
                rest.find(|c| !b.is_ascii_alphanumeric() || c.is_ascii_alphanumeric())
                    .is_some_and(|c| c.eq_ignore_ascii_case(&b))
            });
            if !starts_with || rest.clone().any(|b| b == b' ') {
                continue;
            }
            if let Some(first) = found
                .iter_mut()
                .find(|h| h.term.eq_ignore_ascii_case(entry))
            {
                // Keep the winning pack's position and spelling, but a later
                // pack may also know this word completes the current phrase.
                if first.kind == Match::Prefix && kind == Match::Ending {
                    first.kind = Match::Ending;
                }
            } else if rest.any(|b| b.is_ascii_alphanumeric()) {
                found.push(hit(kind));
            } else {
                found.insert(literal + compact, hit(Match::Compact));
                compact += 1;
            }
        }
    }
    matches
}

pub(crate) fn matches(
    enabled: &[String],
    typed: &str,
    before: &str,
    personal: &crate::predict::personal::Personal,
) -> Matches {
    if enabled.is_empty() || typed.is_empty() {
        return Matches::default();
    }
    // At most two earlier words for a three-word term. Never suggest the
    // remainder of a phrase containing a blocked word.
    let mut previous = Vec::new();
    if let Some(prev) = before.strip_suffix(' ') {
        for word in prev.split_whitespace().rev().take(2) {
            if !word.is_ascii() || word.len() > 32 || personal.is_suppressed(word) {
                break;
            }
            let tail = previous.last().map_or("", String::as_str);
            previous.push(format!("{word} {tail}"));
        }
    }
    ranked(enabled, typed, &previous)
}

impl Hit {
    fn blocked(&self, personal: &crate::predict::personal::Personal) -> bool {
        self.term.split(' ').any(|w| personal.is_suppressed(w))
    }

    fn display(
        &self,
        typed: &str,
        chat: Option<&Pack>,
        caps_locked: bool,
        personal: &crate::predict::personal::Personal,
    ) -> String {
        let chat_case = chat.is_some_and(|pack| {
            self.source == pack.id
                || (self.source == "underclass" && pack.entries.contains(&self.term))
        });
        self.term
            .split(' ')
            .map(|w| {
                personal.display(w).unwrap_or_else(|| {
                    if !chat_case || w != self.term {
                        w.to_owned()
                    } else if caps_locked {
                        w.to_ascii_uppercase()
                    } else {
                        crate::typing::word::match_case(typed, w)
                    }
                })
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

impl Matches {
    pub(crate) fn offer(
        self,
        p: &mut crate::predict::Prediction,
        caps_locked: bool,
        personal: &crate::predict::personal::Personal,
        familiar: impl Fn(&str) -> bool,
    ) {
        use crate::predict::{Candidate, Kind};
        if self.terms.is_empty() {
            return;
        }
        p.typed_known |= self.spelling != Spelling::Absent;
        let ordinary = familiar(&p.typed);
        let competing = ordinary
            || p.candidates.iter().skip(1).any(|c| {
                c.text
                    .get(..p.typed.len())
                    .is_some_and(|s| s.eq_ignore_ascii_case(&p.typed))
                    && familiar(&c.text)
            });
        let chat = self
            .chat
            .filter(|_| caps_locked || p.typed.starts_with(char::is_uppercase));
        let display = |hit: Hit, shown: &[Candidate]| {
            if hit.blocked(personal) {
                return None;
            }
            let text = hit.display(&p.typed, chat, caps_locked, personal);
            if shown.iter().any(|c| {
                c.text == text || (c.kind != Kind::Typed && c.text.eq_ignore_ascii_case(&text))
            }) {
                return None;
            }
            Some((hit, text))
        };
        let context = self
            .terms
            .iter()
            .any(|hit| hit.kind == Match::Ending && !hit.blocked(personal));
        let defer = competing && !context;
        let mut terms = self.terms.into_iter().filter(|hit| {
            !ordinary || hit.kind != Match::Prefix || p.typed.len() * 2 > hit.term.len()
        });
        let fixed = p.autocorrect.or_else(|| p.apostrophe_choice()).unwrap_or(0) + 1;
        let mut at = if defer { p.candidates.len() } else { fixed };
        let mut need_ending = at < 3 && context;
        let mut last = None;
        let limit = if defer { at + 1 } else { 4 };
        while at < limit && at <= p.candidates.len() {
            let from = if defer { fixed } else { at };
            let eligible = |hit| display(hit, &p.candidates[..from]);
            let Some((mut hit, mut text)) = terms.find_map(eligible) else {
                break;
            };
            if at == 3
                && need_ending
                && hit.kind == Match::Prefix
                && let Some(ending) = terms
                    .by_ref()
                    .filter(|h| h.kind == Match::Ending)
                    .find_map(eligible)
            {
                (hit, text) = ending;
            }
            let Hit { source, kind, .. } = hit;
            need_ending &= kind != Match::Ending;
            if let Some(other) = p.candidates[from..]
                .iter()
                .position(|c| c.text.eq_ignore_ascii_case(&text))
            {
                if defer {
                    if kind != Match::Prefix || (!ordinary && !familiar(&text)) {
                        p.candidates[from + other].text = text;
                    }
                    break;
                }
                p.candidates.remove(from + other);
            }
            let tied = last == Some((source, kind));
            last = Some((source, kind));
            p.candidates.insert(
                at,
                Candidate {
                    text,
                    kind: if tied { Kind::PackTie } else { Kind::Pack },
                    score: 0.0,
                    cost: 0.0,
                },
            );
            at += 1;
        }
        p.candidates.truncate(5);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(enabled: &[String], prefix: &str) -> Vec<&'static str> {
        ranked(enabled, prefix, &[])
            .terms
            .into_iter()
            .map(|hit| hit.term)
            .collect()
    }

    #[test]
    fn previews_offer_the_promised_spellings() {
        let expected = [
            (
                "underclass",
                "How to Escape the Permanent Underclass",
                "AGI|ASI|SGI|SSI|NGMI|WAGMI|jippity|copium|IIRC|frfr|iykwim",
            ),
            (
                "chat",
                "My Thumbs Are on Strike",
                "tbf|tbh|wth|wdym|fwiw|iirc|idk|brb|omw|btw|ngl|lmk|tysm|afk|smh|iykyk",
            ),
            (
                "agi",
                "AGI Starter Pack",
                "Claude|Codex|ChatGPT|GPT|jippity|Greptile|Cursor|Grok|Grok Bot|Grok Build|agy|Antigravity|T3 Code|Gemini|DeepSeek|Kimi|MiniMax|Qwen|Astra|Sol|Luna|Terra|Haiku|Opus|Sonnet|Fable|Mythos|GRPO|TTFT|BYOK|GGUF",
            ),
            (
                "dev",
                "It Works on My Machine",
                "GitHub|TypeScript|Rust|Kotlin|VS Code|LGTM|PTAL|YAGNI|a11y|yak shaving",
            ),
            (
                "infra",
                "Just One More YAML File",
                "YAML|Docker|Kubernetes|Terraform|AWS|k3s|k8s|Talos|talosctl|k9s|o11y|CNI|PVC",
            ),
            (
                "db",
                "We Have Postgres at Home",
                "Postgres|PostgreSQL|SQLite|SQL|pgvector|PITR|CDC|HNSW|pg_stat_activity",
            ),
        ];
        assert_eq!(PACKS.len(), expected.len());
        for (pack, (id, name, terms)) in PACKS.iter().zip(expected) {
            assert_eq!((pack.id, pack.name), (id, name));
            assert_eq!(pack.description.lines().count(), 1);
            for term in terms.split('|') {
                assert!(pack.entries.contains(&term), "{name}: {term}");
            }
            let enabled = [id.to_owned()];
            let mut seen = std::collections::HashSet::new();
            for &entry in pack.entries {
                assert!(entry.is_ascii() && entry.trim().len() >= 2);
                assert!(entry.split(' ').count() <= 3, "{entry}");
                let typed = entry.replace(' ', "").to_ascii_lowercase();
                assert_eq!(matches(&enabled, &typed).first(), Some(&entry));
                assert!(seen.insert(typed), "{name}: {entry}");
            }
        }
    }

    #[test]
    fn matches_only_enabled_packs_and_whole_prefixes() {
        assert!(matches(&[], "cla").is_empty());
        assert!(matches(&["unknown".into(), "dev".into()], "cla").is_empty());
        let ai = ["agi".into()];
        for prefix in [
            "", "c", "laude", "Bot", "xGrok", "gr ok", "Grok  B", "grokbots", "å",
        ] {
            assert!(matches(&ai, prefix).is_empty(), "{prefix}");
        }
        assert_eq!(matches(&ai, "t3c"), ["T3 Code", "T3 Chat"]);
        for prefix in ["T3 Code", "t3CODE"] {
            assert_eq!(matches(&ai, prefix), ["T3 Code"]);
        }
        assert_eq!(matches(&ai, "GroK"), ["Grok"]);
        assert!(!matches(&ai, "modelc").contains(&"Model Context Protocol"));
        assert_eq!(matches(&ai, "modelcontextp"), ["Model Context Protocol"]);
        for prefix in ["grokb", "GROK B"] {
            assert_eq!(matches(&ai, prefix), ["Grok Bot", "Grok Build"]);
        }
    }

    #[test]
    fn exact_first_then_pack_priority_without_repeats() {
        let mut ids = ["agi".into(), "underclass".into(), "db".into()];
        for expected in [["AI", "Aider", "AIME"], ["AI", "Airflow", "airdrop"]] {
            assert_eq!(matches(&ids, "jip"), ["jippity"]);
            assert_eq!(matches(&ids, "eacc"), ["eacc", "e/acc"]);
            assert_eq!(matches(&ids, "agI"), ["AGI"]);
            assert!(matches(&ids, "sql").starts_with(&["SQL", "SQLite", "SQLAlchemy"]));
            assert_eq!(matches(&ids, "sqls"), ["SQL Server"]);
            assert!(matches(&ids, "ai").starts_with(&expected));
            ids.reverse();
        }
    }
}
