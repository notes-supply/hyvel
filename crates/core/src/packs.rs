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
        description: "Slang about AI, startups and crypto.",
        entries: &[
            "AGI", "ASI", "SGI", "SSI", "NGMI", "WAGMI", "jippity", "e/acc", "doomer",
            "decel", "accelerationism", "singularity", "superintelligence", "alignment",
            "p(doom)", "takeoff", "FOOM", "scaling laws", "compute", "hyperscaler",
            "vibe coding", "vibe coder", "AI slop", "slop", "post-scarcity", "UBI",
            "founder mode", "build in public", "indie hacker", "solopreneur", "bootstrapped",
            "stealth startup", "pre-seed", "seed round", "Series A", "cap table", "runway",
            "burn rate", "product-market fit", "PMF", "MVP", "MRR", "ARR", "SaaS", "B2B",
            "B2C", "VC", "YC", "Y Combinator", "acquihire", "liquidity event", "unicorn",
            "FOMO", "FUD", "HODL", "DYOR", "NFA", "IYKYK", "LFG", "ATH", "ROI", "DCA",
            "Bitcoin", "BTC", "Ethereum", "ETH", "Solana", "DeFi", "Web3", "stablecoin",
            "memecoin", "airdrop", "onchain", "tokenomics", "degen", "rekt", "rug pull",
            "diamond hands", "paper hands", "bagholder", "bullish", "bearish", "hopium",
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
        ],
    },
    Pack {
        id: "infra",
        name: "Just One More YAML File",
        description: "Containers, cloud services, deployment and monitoring tools.",
        entries: &[
            "YAML", "Docker", "Dockerfile", "Docker Compose", "Kubernetes", "K8s", "kubectl",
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
        ],
    },
];

/// Match two or more characters from the start of an entry, ignoring ASCII
/// case. Spaces between words may be omitted.
/// Exact spellings come first, then prefixes in catalogue order, regardless
/// of the order the packs were enabled in.
fn matches(enabled: &[String], prefix: &str) -> Vec<&'static str> {
    let mut found = Vec::new();
    if enabled.is_empty() || prefix.len() < 2 {
        return found;
    }
    for pack in PACKS {
        if !enabled.iter().any(|id| id == pack.id) {
            continue;
        }
        for &entry in pack.entries {
            let mut rest = entry.bytes().peekable();
            let starts_with = prefix.bytes().all(|b| {
                if b != b' ' {
                    rest.next_if_eq(&b' ');
                }
                rest.next().is_some_and(|c| c.eq_ignore_ascii_case(&b))
            });
            if starts_with && !found.contains(&entry) {
                if rest.next().is_none() {
                    found.insert(0, entry);
                } else {
                    found.push(entry);
                }
            }
        }
    }
    found
}

/// Manual choices only. Never let a model change an exact term on Space,
/// or let the extra choices move the highlight off the model's correction.
pub(crate) fn offer(
    p: &mut crate::predict::Prediction,
    enabled: &[String],
    before: &str,
    personal: &crate::predict::personal::Personal,
) {
    use crate::predict::{Candidate, Kind};

    let mut terms = matches(enabled, &p.typed);
    if terms
        .first()
        .is_some_and(|s| s.eq_ignore_ascii_case(&p.typed))
    {
        p.typed_known = true;
        // A two-word edit may correct only the preceding word ("its where").
        if p.fix
            .as_ref()
            .is_none_or(|f| f.replacement.split(' ').next_back() != Some(&p.typed))
        {
            p.fix = None;
            p.autocorrect = None;
        }
    }
    // The longest phrases have three words. Match their already committed
    // prefix, offering only "Protocol" after "model context ".
    if let Some(prev) = before.strip_suffix(' ') {
        let mut prefix = String::new();
        for word in prev.split_whitespace().rev().take(2) {
            if !word.is_ascii() || word.len() > 32 || personal.is_suppressed(word) {
                break;
            }
            prefix.insert(0, ' ');
            prefix.insert_str(0, word);
            for phrase in matches(enabled, &format!("{prefix}{}", p.typed))
                .into_iter()
                .rev()
            {
                if phrase[..prefix.len()].eq_ignore_ascii_case(&prefix) {
                    terms.insert(0, &phrase[prefix.len()..]);
                }
            }
        }
    }
    let mut at = p.autocorrect.unwrap_or(0) + 1;
    for term in terms {
        if at >= 4 || at > p.candidates.len() {
            break;
        }
        if term.split(' ').any(|w| personal.is_suppressed(w)) {
            continue;
        }
        let text = term
            .split(' ')
            .map(|w| personal.display(w).unwrap_or_else(|| w.to_owned()))
            .collect::<Vec<_>>()
            .join(" ");
        if p.candidates[..at].iter().any(|c| {
            c.text == text || (c.kind != Kind::Typed && c.text.eq_ignore_ascii_case(&text))
        }) {
            continue;
        }
        if let Some(other) = p.candidates[at..]
            .iter()
            .position(|c| c.text.eq_ignore_ascii_case(&text))
        {
            p.candidates.remove(at + other);
        }
        p.candidates.insert(
            at,
            Candidate {
                text,
                kind: Kind::Completion,
                score: 0.0,
                cost: 0.0,
            },
        );
        at += 1;
    }
    p.candidates.truncate(5);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_offer_the_promised_spellings() {
        let expected = [
            (
                "underclass",
                "How to Escape the Permanent Underclass",
                "AGI|ASI|SGI|SSI|NGMI|WAGMI|jippity",
            ),
            (
                "agi",
                "AGI Starter Pack",
                "Claude|Codex|ChatGPT|GPT|jippity|Greptile|Cursor|Grok|Grok Bot|Grok Build|agy|Antigravity|T3 Code|Gemini|DeepSeek|Kimi|MiniMax|Qwen|Astra|Sol|Luna|Terra|Haiku|Opus|Sonnet|Fable|Mythos",
            ),
            (
                "dev",
                "It Works on My Machine",
                "GitHub|TypeScript|Rust|Kotlin|VS Code",
            ),
            (
                "infra",
                "Just One More YAML File",
                "YAML|Docker|Kubernetes|Terraform|AWS",
            ),
            (
                "db",
                "We Have Postgres at Home",
                "Postgres|PostgreSQL|SQLite|SQL|pgvector",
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
            for &entry in pack.entries {
                assert!(entry.is_ascii() && entry.trim().len() >= 2);
                let typed = entry.replace(' ', "").to_ascii_lowercase();
                assert_eq!(matches(&enabled, &typed).first(), Some(&entry));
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
        assert_eq!(matches(&ai, "GroK"), ["Grok", "Grok Bot", "Grok Build"]);
        for prefix in ["grokb", "GROK B"] {
            assert_eq!(matches(&ai, prefix), ["Grok Bot", "Grok Build"]);
        }
    }

    #[test]
    fn exact_first_then_catalogue_order_without_repeats() {
        let mut ids = ["agi".into(), "underclass".into(), "agi".into(), "db".into()];
        for _ in 0..2 {
            assert_eq!(matches(&ids, "jip"), ["jippity"]);
            assert_eq!(matches(&ids, "agI"), ["AGI"]);
            assert_eq!(
                matches(&ids, "sql"),
                ["SQL", "SQLite", "SQL Server", "SQLAlchemy"]
            );
            assert_eq!(matches(&ids, "ai"), ["AI", "AI slop", "airdrop", "Aider"]);
            ids.reverse();
        }
    }
}
