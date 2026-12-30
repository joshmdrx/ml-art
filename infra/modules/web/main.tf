/**
 * Next.js web app, deployed all-AWS via OpenNext.
 *
 * Shape:
 *
 *   CloudFront (web_domain = apex)
 *     ├── /_next/static/*   → S3 (web_assets_bucket)  ─ immutable, long TTL
 *     ├── /public/*         → S3 (web_assets_bucket)  ─ medium TTL
 *     ├── /_next/image*     → image-optim Lambda      ─ TODO Phase 2
 *     └── /*                → server Lambda (Function URL origin)
 *
 * OpenNext (`open-next` npm package) is run during the CI build
 * step against the Next.js project; it produces:
 *   - `.open-next/server-function/`  → zipped into the server lambda
 *   - `.open-next/assets/`           → synced to the S3 assets bucket
 *   - `.open-next/cache/`            → ISR cache (S3 + DynamoDB for tag
 *                                      revalidation; TODO Phase 2)
 *
 * Why CloudFront in front of the Function URL (vs Route53 → URL):
 *   - Custom domain on the apex needs CloudFront — Function URLs only
 *     give you an AWS-owned hostname.
 *   - Static assets get served from S3 without invoking Lambda (the
 *     whole point of OpenNext over pure SSR-on-Lambda).
 *   - WAF attachment point if we want one on the web tier later.
 *
 * Lambda runtime: Node.js 20 ARM64. OpenNext bundles plain JS so
 * there's no cross-compile pain — ARM64 is purely a price/perf win.
 */

terraform {
  required_providers {
    aws = {
      source                = "hashicorp/aws"
      configuration_aliases = [aws.us_east_1]
    }
    archive = {
      source = "hashicorp/archive"
    }
    cloudflare = {
      source = "cloudflare/cloudflare"
    }
  }
}

variable "name_prefix" {
  description = "Resource name prefix."
  type        = string
}

variable "web_domain" {
  description = "FQDN the web app serves at (apex)."
  type        = string
}

variable "web_assets_bucket" {
  description = "S3 bucket name for OpenNext static output."
  type        = string
}

variable "lambda_memory_mb" {
  description = "Server-Lambda memory."
  type        = number
}

variable "lambda_timeout_s" {
  description = "Server-Lambda per-request timeout."
  type        = number
}

variable "lambda_architecture" {
  description = "arm64 or x86_64."
  type        = string
}

variable "cloudflare_zone_id" {
  description = "Cloudflare zone ID — for the apex CNAME record (CNAME-flattened by Cloudflare into A/AAAA at resolve time)."
  type        = string
}

variable "acm_cert_arn" {
  description = "us-east-1 ACM cert covering the apex (and www, via SAN)."
  type        = string
}

variable "api_url" {
  description = "Full URL of the API — wired into the server Lambda as NEXT_PUBLIC_API_BASE_URL (and the build-time equivalent for OpenNext)."
  type        = string
}

variable "images_cdn_url" {
  description = "Full URL of the image CDN — wired in for srcset rewrites on rendered pages."
  type        = string
}

variable "config_parameter_path" {
  description = "SSM path prefix the server lambda reads on cold start (Clerk keys, Mapbox token, etc.)."
  type        = string
}

variable "waf_rate_limit_per_5min" {
  description = "Per-IP requests/5min ceiling. Same as the api WAF — both surfaces are write paths (web has /sign-up, /v1/upload via the SSR proxy)."
  type        = number
}

# ─── Placeholder Lambda payload ──────────────────────────────────────────────

data "archive_file" "placeholder" {
  type        = "zip"
  output_path = "${path.module}/.terraform/placeholder.zip"

  source {
    filename = "index.mjs"
    content  = <<-EOT
      // Placeholder web-server lambda. Replaced by CI's OpenNext build.
      export const handler = async (event) => {
        return {
          statusCode: 200,
          headers: { "content-type": "text/html; charset=utf-8" },
          body: "<!doctype html><html><body><h1>ml-art</h1><p>Infra is up. The Next.js app hasn't been deployed yet.</p></body></html>",
        };
      };
    EOT
  }
}

# ─── S3 assets bucket ────────────────────────────────────────────────────────

resource "aws_s3_bucket" "web_assets" {
  bucket = var.web_assets_bucket
}

resource "aws_s3_bucket_server_side_encryption_configuration" "web_assets" {
  bucket = aws_s3_bucket.web_assets.id
  rule {
    apply_server_side_encryption_by_default {
      sse_algorithm = "AES256"
    }
  }
}

resource "aws_s3_bucket_public_access_block" "web_assets" {
  bucket                  = aws_s3_bucket.web_assets.id
  block_public_acls       = true
  block_public_policy     = true
  ignore_public_acls      = true
  restrict_public_buckets = true
}

# ─── Log group ───────────────────────────────────────────────────────────────

resource "aws_cloudwatch_log_group" "web" {
  name              = "/aws/lambda/${var.name_prefix}-web"
  retention_in_days = 14
}

# ─── IAM ─────────────────────────────────────────────────────────────────────

data "aws_iam_policy_document" "lambda_assume" {
  statement {
    actions = ["sts:AssumeRole"]
    principals {
      type        = "Service"
      identifiers = ["lambda.amazonaws.com"]
    }
  }
}

resource "aws_iam_role" "web_lambda" {
  name               = "${var.name_prefix}-web-lambda"
  assume_role_policy = data.aws_iam_policy_document.lambda_assume.json
}

data "aws_iam_policy_document" "web_lambda" {
  statement {
    sid       = "Logs"
    actions   = ["logs:CreateLogStream", "logs:PutLogEvents"]
    resources = ["${aws_cloudwatch_log_group.web.arn}:*"]
  }

  statement {
    sid     = "SsmRead"
    actions = ["ssm:GetParametersByPath", "ssm:GetParameter", "ssm:GetParameters"]
    resources = [
      "arn:aws:ssm:*:*:parameter${trimsuffix(var.config_parameter_path, "/")}",
      "arn:aws:ssm:*:*:parameter${var.config_parameter_path}*",
    ]
  }
}

resource "aws_iam_role_policy" "web_lambda" {
  name   = "${var.name_prefix}-web-lambda"
  role   = aws_iam_role.web_lambda.id
  policy = data.aws_iam_policy_document.web_lambda.json
}

# ─── Server Lambda + Function URL ────────────────────────────────────────────

resource "aws_lambda_function" "web_server" {
  function_name = "${var.name_prefix}-web"
  role          = aws_iam_role.web_lambda.arn

  runtime       = "nodejs20.x"
  handler       = "index.handler"
  architectures = [var.lambda_architecture]
  memory_size   = var.lambda_memory_mb
  timeout       = var.lambda_timeout_s

  filename         = data.archive_file.placeholder.output_path
  source_code_hash = data.archive_file.placeholder.output_base64sha256

  environment {
    variables = {
      CONFIG_PARAMETER_PATH    = var.config_parameter_path
      NEXT_PUBLIC_API_BASE_URL = var.api_url
      IMAGES_CDN_URL           = var.images_cdn_url
    }
  }

  depends_on = [aws_cloudwatch_log_group.web]

  lifecycle {
    ignore_changes = [
      filename,
      source_code_hash,
      environment,
    ]
  }
}

# ─── API Gateway HTTP API (v2) ───────────────────────────────────────────────
# Sits between CloudFront and Lambda. See modules/api/ for the full
# rationale; same shape here (CloudFront → APIG → Lambda).

resource "aws_apigatewayv2_api" "web" {
  name          = "${var.name_prefix}-web"
  protocol_type = "HTTP"
  description   = "HTTP API in front of the web (OpenNext) Lambda. CloudFront's default origin attaches here."
}

resource "aws_apigatewayv2_integration" "web" {
  api_id                 = aws_apigatewayv2_api.web.id
  integration_type       = "AWS_PROXY"
  integration_uri        = aws_lambda_function.web_server.invoke_arn
  integration_method     = "POST"
  payload_format_version = "2.0"
  timeout_milliseconds   = 29000

  # Pin the Lambda's view of `Host` to the canonical public hostname.
  #
  # Without this, the Lambda receives `Host: <apigw-invoke>.execute-api.…`
  # because CloudFront's `AllViewerExceptHostHeader` origin policy strips
  # the original viewer Host (required for SNI compatibility with the
  # API Gateway certificate). Clerk's middleware then constructs all
  # absolute URLs — including the `redirect_url` in its session-handshake
  # 307 — from that wrong host, and Clerk's Frontend API rejects with
  # "redirect_url is invalid" because the API Gateway URL isn't an
  # allowed origin.
  #
  # API Gateway parameter mapping lets us rewrite headers at the
  # integration → Lambda boundary. Overwriting Host here means every
  # downstream consumer (clerkMiddleware, headers().get('host'),
  # request-derived URL helpers) sees `wander.gallery` natively without
  # any middleware-layer reconstruction (which hung the Lambda at 10s
  # when we tried).
  request_parameters = {
    "overwrite:header.Host" = "wander.gallery"
  }
}

resource "aws_apigatewayv2_route" "web_default" {
  api_id    = aws_apigatewayv2_api.web.id
  route_key = "$default"
  target    = "integrations/${aws_apigatewayv2_integration.web.id}"
}

resource "aws_apigatewayv2_stage" "web" {
  api_id      = aws_apigatewayv2_api.web.id
  name        = "$default"
  auto_deploy = true
}

resource "aws_lambda_permission" "apigw_invoke" {
  statement_id  = "AllowAPIGatewayInvoke"
  action        = "lambda:InvokeFunction"
  function_name = aws_lambda_function.web_server.function_name
  principal     = "apigateway.amazonaws.com"
  source_arn    = "${aws_apigatewayv2_api.web.execution_arn}/*/*"
}

# ─── Keep-warm — T-094 ───────────────────────────────────────────────────────
# ~0.8s of every cold start here is loading the Next.js server bundle,
# and with a thin drip of visitors most page loads paid it. OpenNext's
# Lambda wrapper answers `{"type":"warmer"}` events before any request
# handling (no render, no API call), so this keeps one container warm
# for free. Pairs with the api module's ping.
resource "aws_cloudwatch_event_rule" "web_keep_warm" {
  name                = "${var.name_prefix}-web-keep-warm"
  description         = "T-094 - ping the web Lambda every 5 minutes so visitors don't hit cold starts."
  schedule_expression = "rate(5 minutes)"
}

resource "aws_cloudwatch_event_target" "web_keep_warm" {
  rule      = aws_cloudwatch_event_rule.web_keep_warm.name
  target_id = "web-lambda"
  arn       = aws_lambda_function.web_server.arn
  input     = jsonencode({ type = "warmer", delay = 0 })
}

resource "aws_lambda_permission" "events_keep_warm" {
  statement_id  = "AllowEventBridgeKeepWarm"
  action        = "lambda:InvokeFunction"
  function_name = aws_lambda_function.web_server.function_name
  principal     = "events.amazonaws.com"
  source_arn    = aws_cloudwatch_event_rule.web_keep_warm.arn
}

# ─── CloudFront ──────────────────────────────────────────────────────────────
# Two origins, path-based behaviours:
#   /_next/static/*  → S3 (immutable, long TTL)
#   /public/*        → S3 (medium TTL)
#   default (SSR)    → API Gateway → Lambda

resource "aws_cloudfront_origin_access_control" "web_assets" {
  name                              = "${var.name_prefix}-web-assets-oac"
  description                       = "OAC for the web CloudFront → S3 assets bucket."
  origin_access_control_origin_type = "s3"
  signing_behavior                  = "always"
  signing_protocol                  = "sigv4"
}

# ─── WAF — T-034 (web tier) ─────────────────────────────────────────────────
# Mirrors the api WAF: rate-based per-IP + AWS managed common rules.
# Distinct ACL (not shared with api) so we can tune limits independently
# — web traffic is mostly static-asset GETs cached at CloudFront so it
# rarely hits the rate-limit; the api's mix is more dynamic. Both ACLs
# live in us-east-1 since CLOUDFRONT-scoped WAF is region-pinned there.

# ─── Abusive-bot user-agents ─────────────────────────────────────────────────
# Crawlers that enumerate the unbounded /search facet space
# (?artist=&location=&map=&bbox=), each hit fanning out to ~5 Rust API
# calls + a Neon write — drove the DB over its free tier with zero real
# users (cost incident 2026-07). robots.txt (web/src/app/robots.ts) asks
# them to stop, but it's advisory: GPTBot bursts tripped the rate limit,
# while PetalBot rotates across 114.119.0.0/16 so per-IP limiting never
# catches it. This set is the enforced backstop — matched case-insensitively
# against the User-Agent header by the BlockAbusiveBots rule below.
#
# Keep it tight: only crawlers we've observed abusing /search. Do NOT add
# Googlebot / Bingbot — we want those indexing the content routes.
resource "aws_wafv2_regex_pattern_set" "web_blocked_bots" {
  provider = aws.us_east_1

  name        = "${var.name_prefix}-web-blocked-bots"
  description = "User-agents blocked outright - crawlers that ignore robots.txt and enumerate /search. Cost incident 2026-07."
  scope       = "CLOUDFRONT"

  regular_expression {
    regex_string = "petalbot"
  }
  regular_expression {
    regex_string = "gptbot"
  }
  # 2026-11: seen enumerating /search after robots.txt failed to deploy.
  regular_expression {
    regex_string = "reflectionbot"
  }
  regular_expression {
    regex_string = "reconx"
  }
  regular_expression {
    regex_string = "bytespider"
  }
  # T-092 (2026-11-20): SEO / brand-monitoring crawlers ignoring the
  # /search Disallow — ~2.9k of ~5k allowed web requests over 2 days,
  # enough to stop Neon ever scaling to zero.
  regular_expression {
    regex_string = "serankingbacklinksbot"
  }
  regular_expression {
    regex_string = "riverbot"
  }
  regular_expression {
    regex_string = "awariobot"
  }
  # T-092 (2026-11-26): Meta's AI-training crawler. Declared honestly
  # but ~24k JS-rendered page loads in 2 days (incl. the disallowed
  # /search), keeping Neon awake ~90%. Link previews use
  # facebookexternalhit, which stays allowed.
  regular_expression {
    regex_string = "meta-externalagent"
  }
  # T-092 (2026-12-06): ElevenLabs' crawler — ~1.9k artwork-page loads
  # in three days from 52 IPs, no Fetch Metadata.
  regular_expression {
    regex_string = "elevenlabscrawler"
  }
}

# HTTP-library user-agents. The web tier serves browsers; scripted
# clients hitting it (curl, python-requests, Go, …) are scrapers. Matched
# against the lowercased UA, anchored at the start so a browser UA that
# merely mentions one of these can't match. Our own smoke test
# (scripts/smoke-prod.sh) sends its own UA so it isn't caught.
# Not applied to the api ACL — the web Lambda calls the API as `node`.
resource "aws_wafv2_regex_pattern_set" "web_scraper_tools" {
  provider = aws.us_east_1

  name        = "${var.name_prefix}-web-scraper-tools"
  description = "HTTP-library user-agents blocked on the web tier - scripted scrapers, not browsers. 2026-11."
  scope       = "CLOUDFRONT"

  regular_expression {
    regex_string = "^(curl|wget|python-requests|python-urllib|go-http-client|scrapy|okhttp|libwww-perl|aiohttp|axios|node-fetch|java/)"
  }
}

# Meta's network, for BlockMetaUndeclaredCrawler (T-092). Only the range
# the crawler was seen on; Meta's full list is AS32934 if it moves.
resource "aws_wafv2_ip_set" "meta_crawler_networks" {
  provider = aws.us_east_1

  name               = "${var.name_prefix}-web-meta-networks"
  description        = "Meta AS32934 IPv6 range used by a spoofed-Chrome crawler - T-092, 2026-11"
  scope              = "CLOUDFRONT"
  ip_address_version = "IPV6"
  addresses          = ["2a03:2880::/32"]
}

# User-agents Meta's legitimate fetchers declare: link previews
# (facebookexternalhit, facebot, facebookcatalog), WhatsApp previews and
# meta-externalfetcher (user-initiated fetches). Requests from Meta's
# network with any of these are let through; everything else from there
# is blocked. meta-externalagent (AI training crawler) is deliberately
# not here — it's in web_blocked_bots.
resource "aws_wafv2_regex_pattern_set" "meta_declared_agents" {
  provider = aws.us_east_1

  name        = "${var.name_prefix}-web-meta-declared-agents"
  description = "UAs that Meta link-preview fetchers declare - exempt from the Meta crawler block - T-092"
  scope       = "CLOUDFRONT"

  regular_expression {
    regex_string = "facebookexternalhit|facebot|facebookcatalog|meta-externalfetcher|whatsapp"
  }
}

# Crawlers + link-preview fetchers we WANT on the content pages, matched
# against the lowercased UA. They don't send Fetch Metadata, so
# PagesRequireFetchMetadata (below) exempts them. A UA is trivially
# spoofed, so this is a cost filter, not authentication: the scraper it
# targets (T-092, 2026-12) rotates ordinary Chrome/Safari UAs.
# Search engines, AI *search* / user-initiated fetchers (they send
# visitors), and link previews for the places artists share links.
# Each regex must stay under WAF's 200-character limit.
resource "aws_wafv2_regex_pattern_set" "web_declared_crawlers" {
  provider = aws.us_east_1

  name        = "${var.name_prefix}-web-declared-crawlers"
  description = "Search engines and link-preview bots exempt from the page Fetch Metadata rule - T-092, 2026-12"
  scope       = "CLOUDFRONT"

  # Search engines.
  regular_expression {
    regex_string = "googlebot|google-inspectiontool|storebot-google|adsbot-google|feedfetcher-google|google-read-aloud|bingbot|bingpreview|msnbot|duckduckbot|applebot|yandexbot"
  }
  # AI search + user-initiated fetches (not training crawlers).
  regular_expression {
    regex_string = "oai-searchbot|chatgpt-user|claude-searchbot|claude-user|perplexitybot|perplexity-user|duckassistbot"
  }
  # Link previews.
  regular_expression {
    regex_string = "facebookexternalhit|facebot|meta-externalfetcher|whatsapp|twitterbot|linkedinbot|slackbot|slack-imgproxy|discordbot|telegrambot|pinterest|redditbot|skypeuripreview|microsoftpreview"
  }
  regular_expression {
    regex_string = "embedly|iframely|mastodon|bluesky|cardyb|snapchat|viber|google-pagerenderer"
  }
}

# Paths only secrets / CMS scanners ask for: dotfiles (except
# /.well-known), env and credential files, WordPress, PHP. None exist on
# this Next.js app, but each probe still ran the web Lambda to render a
# 404 — one scanner sent ~1k in a morning (2026-12-13). Matched against
# the lowercased path. WAF regex has no lookaround, so dotfiles are
# listed rather than "anything but .well-known".
resource "aws_wafv2_regex_pattern_set" "web_probe_paths" {
  provider = aws.us_east_1

  name        = "${var.name_prefix}-web-probe-paths"
  description = "Paths requested only by secrets / CMS scanners - T-092, 2026-12"
  scope       = "CLOUDFRONT"

  regular_expression {
    regex_string = "^/\\.(git|env|ssh|aws|azure|gcp|config|svn|hg|idea|vscode|kube|m2|circleci|github|gitlab|docker|claude|continue|ds_store|npmrc|htaccess|htpasswd|bash_history)"
  }
  regular_expression {
    regex_string = "^/(wp-|wordpress|xmlrpc\\.php|actuator|_profiler|phpinfo|phpmyadmin|cgi-bin|vendor/|administrator|config(/|\\.|$))"
  }
  regular_expression {
    regex_string = "\\.(php|asp|aspx|jsp|cgi|sql|bak|env|ini|yml|yaml)$"
  }
  regular_expression {
    regex_string = "^/[^/]*(credentials|secrets?)[^/]*\\.json$"
  }
}

resource "aws_wafv2_web_acl" "web" {
  provider = aws.us_east_1

  name        = "${var.name_prefix}-web"
  description = "Rate limit + AWS common rules in front of the web CloudFront distribution."
  scope       = "CLOUDFRONT"

  default_action {
    allow {}
  }

  # Evaluated first (priority 0): drop known abusive crawlers by UA before
  # they consume rate-limit budget or reach the origin. See the regex
  # pattern set above for the rationale + the "keep it tight" warning.
  rule {
    name     = "BlockAbusiveBots"
    priority = 0

    action {
      block {}
    }

    statement {
      regex_pattern_set_reference_statement {
        arn = aws_wafv2_regex_pattern_set.web_blocked_bots.arn

        field_to_match {
          single_header {
            name = "user-agent" # WAF requires the header name lowercased
          }
        }

        # Lowercase the UA before matching so the pattern set can stay
        # lowercase and still catch "PetalBot" / "GPTBot".
        text_transformation {
          priority = 0
          type     = "LOWERCASE"
        }
      }
    }

    visibility_config {
      cloudwatch_metrics_enabled = true
      metric_name                = "${var.name_prefix}-web-blocked-bots"
      sampled_requests_enabled   = true
    }
  }

  rule {
    name     = "RateLimitPerIp"
    priority = 1

    action {
      block {}
    }

    statement {
      rate_based_statement {
        limit              = var.waf_rate_limit_per_5min
        aggregate_key_type = "IP"
      }
    }

    visibility_config {
      cloudwatch_metrics_enabled = true
      metric_name                = "${var.name_prefix}-web-rate-limit"
      sampled_requests_enabled   = true
    }
  }

  rule {
    name     = "AWSManagedCommonRules"
    priority = 2

    override_action {
      none {}
    }

    statement {
      managed_rule_group_statement {
        name        = "AWSManagedRulesCommonRuleSet"
        vendor_name = "AWS"

        # All four body-inspection rules below false-positive on
        # multipart image uploads. Server Actions on /studio + /onboarding
        # post PNGs/JPEGs whose embedded metadata routinely looks like
        # an attack pattern to AWS's regex:
        #   - SizeRestrictions_BODY    — body > 8KB (any real image)
        #   - CrossSiteScripting_BODY  — Adobe XMP `xmlns:x="adobe:ns:meta/"`
        #     in PNGs from Photoshop / Lightroom / Affinity etc. — confirmed
        #     blocking real uploads (WAF log 2026-06-22T12:47Z).
        #   - GenericLFI_BODY / GenericRFI_BODY / EC2MetaDataSSRF_BODY —
        #     random binary byte sequences in image data can match these
        #     pre-emptively; demoted together because the cause is identical.
        # All four still COUNT (so we can see them in metrics + sampled
        # requests if abuse patterns emerge); they just don't terminate.
        # Defence-in-depth: app-layer validates the upload mime, dimensions,
        # and pixel content via moderation; that's the real guard for a
        # binary-upload route, not WAF body regex.
        rule_action_override {
          name = "SizeRestrictions_BODY"
          action_to_use {
            count {}
          }
        }
        rule_action_override {
          name = "CrossSiteScripting_BODY"
          action_to_use {
            count {}
          }
        }
        rule_action_override {
          name = "GenericLFI_BODY"
          action_to_use {
            count {}
          }
        }
        rule_action_override {
          name = "GenericRFI_BODY"
          action_to_use {
            count {}
          }
        }
        rule_action_override {
          name = "EC2MetaDataSSRF_BODY"
          action_to_use {
            count {}
          }
        }
      }
    }

    visibility_config {
      cloudwatch_metrics_enabled = true
      metric_name                = "${var.name_prefix}-web-common-rules"
      sampled_requests_enabled   = true
    }
  }

  # 2026-11 — the July UA block only named two crawlers; the next wave
  # sent no user-agent at all, or an HTTP-library one (curl, python, Go),
  # and kept fanning /search out into the API + Neon (Neon's quota ran out
  # ~Oct 19 and the site was down until Nov 1). Every real browser sends a
  # UA, so on the web tier "missing or scripted UA" = scraper.
  rule {
    name     = "BlockScraperUserAgents"
    priority = 3

    action {
      block {}
    }

    statement {
      or_statement {
        # No User-Agent header at all.
        statement {
          not_statement {
            statement {
              size_constraint_statement {
                comparison_operator = "GT"
                size                = 0
                field_to_match {
                  single_header {
                    name = "user-agent"
                  }
                }
                text_transformation {
                  priority = 0
                  type     = "NONE"
                }
              }
            }
          }
        }
        # An HTTP-library User-Agent.
        statement {
          regex_pattern_set_reference_statement {
            arn = aws_wafv2_regex_pattern_set.web_scraper_tools.arn
            field_to_match {
              single_header {
                name = "user-agent"
              }
            }
            text_transformation {
              priority = 0
              type     = "LOWERCASE"
            }
          }
        }
      }
    }

    visibility_config {
      cloudwatch_metrics_enabled = true
      metric_name                = "${var.name_prefix}-web-scraper-uas"
      sampled_requests_enabled   = true
    }
  }

  # /search is the expensive route (SSR + ~4-call API fan-out + Neon), so
  # it gets a much tighter per-IP budget than the site-wide 1000/5min.
  # 200/5min still leaves headroom for a human panning the map (each pan
  # rewrites ?bbox= and refetches the RSC payload).
  rule {
    name     = "SearchRateLimitPerIp"
    priority = 4

    action {
      block {}
    }

    statement {
      rate_based_statement {
        limit              = 200
        aggregate_key_type = "IP"

        scope_down_statement {
          byte_match_statement {
            search_string         = "/search"
            positional_constraint = "STARTS_WITH"
            field_to_match {
              uri_path {}
            }
            text_transformation {
              priority = 0
              type     = "LOWERCASE"
            }
          }
        }
      }
    }

    visibility_config {
      cloudwatch_metrics_enabled = true
      metric_name                = "${var.name_prefix}-web-search-rate-limit"
      sampled_requests_enabled   = true
    }
  }

  # T-092 (2026-11-21): the crawlers still on /search spoof a Chrome UA
  # from residential-proxy pools (one fingerprint: 646 requests from 638
  # IPs in 16h), so neither the UA lists nor the per-IP rate limit catch
  # them — and they kept Neon awake 24/7. They don't send Fetch Metadata
  # headers; every current browser sends `Sec-Fetch-Mode` on navigations
  # and fetches (Chrome/Edge 2019+, Firefox 2021+, Safari 16.4+), and
  # Next.js client navigations are fetches. /search is robots-disallowed,
  # so search engines lose nothing. scripts/smoke-prod.sh sends it too.
  rule {
    name     = "SearchRequiresFetchMetadata"
    priority = 5

    action {
      block {}
    }

    statement {
      and_statement {
        statement {
          byte_match_statement {
            search_string         = "/search"
            positional_constraint = "STARTS_WITH"
            field_to_match {
              uri_path {}
            }
            text_transformation {
              priority = 0
              type     = "LOWERCASE"
            }
          }
        }
        statement {
          not_statement {
            statement {
              size_constraint_statement {
                comparison_operator = "GT"
                size                = 0
                field_to_match {
                  single_header {
                    name = "sec-fetch-mode"
                  }
                }
                text_transformation {
                  priority = 0
                  type     = "NONE"
                }
              }
            }
          }
        }
      }
    }

    visibility_config {
      cloudwatch_metrics_enabled = true
      metric_name                = "${var.name_prefix}-web-search-fetch-metadata"
      sampled_requests_enabled   = true
    }
  }

  # T-092 (2026-11-24): a crawler on Meta's own network (2a03:2880::/32)
  # sending a spoofed Chrome UA walked every /artworks page — ~1.9k page
  # loads in two days, two thirds of what was left keeping Neon awake.
  # Meta's honest agents (link previews for Facebook / Instagram /
  # WhatsApp shares) say who they are, so only block Meta-network
  # requests that DON'T.
  rule {
    name     = "BlockMetaUndeclaredCrawler"
    priority = 6

    action {
      block {}
    }

    statement {
      and_statement {
        statement {
          ip_set_reference_statement {
            arn = aws_wafv2_ip_set.meta_crawler_networks.arn
          }
        }
        statement {
          not_statement {
            statement {
              regex_pattern_set_reference_statement {
                arn = aws_wafv2_regex_pattern_set.meta_declared_agents.arn
                field_to_match {
                  single_header {
                    name = "user-agent"
                  }
                }
                text_transformation {
                  priority = 0
                  type     = "LOWERCASE"
                }
              }
            }
          }
        }
      }
    }

    visibility_config {
      cloudwatch_metrics_enabled = true
      metric_name                = "${var.name_prefix}-web-meta-undeclared"
      sampled_requests_enabled   = true
    }
  }

  # T-092 (2026-12-06): SearchRequiresFetchMetadata moved the residential-
  # proxy scrapers off /search and onto the content pages — ~1.1k IPs
  # with rotating Chrome/Safari UAs, 1-2 artwork pages each, >90% of
  # /artworks traffic, none sending Sec-Fetch-Mode. Same test as /search,
  # on the home + artist + artwork + neighbourhood pages, except for
  # declared crawlers and link-preview bots (which never send it), and
  # OG images (fetched by preview bots we haven't listed).
  rule {
    name     = "PagesRequireFetchMetadata"
    priority = 7

    action {
      block {}
    }

    statement {
      and_statement {
        # One of the content pages.
        statement {
          or_statement {
            statement {
              byte_match_statement {
                search_string         = "/"
                positional_constraint = "EXACTLY"
                field_to_match {
                  uri_path {}
                }
                text_transformation {
                  priority = 0
                  type     = "NONE"
                }
              }
            }
            dynamic "statement" {
              for_each = ["/artworks/", "/artists/", "/neighborhoods"]
              content {
                byte_match_statement {
                  search_string         = statement.value
                  positional_constraint = "STARTS_WITH"
                  field_to_match {
                    uri_path {}
                  }
                  text_transformation {
                    priority = 0
                    type     = "LOWERCASE"
                  }
                }
              }
            }
          }
        }
        # No Sec-Fetch-Mode header.
        statement {
          not_statement {
            statement {
              size_constraint_statement {
                comparison_operator = "GT"
                size                = 0
                field_to_match {
                  single_header {
                    name = "sec-fetch-mode"
                  }
                }
                text_transformation {
                  priority = 0
                  type     = "NONE"
                }
              }
            }
          }
        }
        # Not an OG image.
        statement {
          not_statement {
            statement {
              byte_match_statement {
                search_string         = "opengraph-image"
                positional_constraint = "CONTAINS"
                field_to_match {
                  uri_path {}
                }
                text_transformation {
                  priority = 0
                  type     = "LOWERCASE"
                }
              }
            }
          }
        }
        # Not a declared crawler / link-preview bot.
        statement {
          not_statement {
            statement {
              regex_pattern_set_reference_statement {
                arn = aws_wafv2_regex_pattern_set.web_declared_crawlers.arn
                field_to_match {
                  single_header {
                    name = "user-agent"
                  }
                }
                text_transformation {
                  priority = 0
                  type     = "LOWERCASE"
                }
              }
            }
          }
        }
      }
    }

    visibility_config {
      cloudwatch_metrics_enabled = true
      metric_name                = "${var.name_prefix}-web-pages-fetch-metadata"
      sampled_requests_enabled   = true
    }
  }

  # T-092 (2026-12-16): secrets / CMS scanner paths — see the
  # web_probe_paths pattern set.
  rule {
    name     = "BlockProbePaths"
    priority = 8

    action {
      block {}
    }

    statement {
      regex_pattern_set_reference_statement {
        arn = aws_wafv2_regex_pattern_set.web_probe_paths.arn
        field_to_match {
          uri_path {}
        }
        text_transformation {
          priority = 0
          type     = "LOWERCASE"
        }
      }
    }

    visibility_config {
      cloudwatch_metrics_enabled = true
      metric_name                = "${var.name_prefix}-web-probe-paths"
      sampled_requests_enabled   = true
    }
  }

  # T-092 (2026-12-29): over Christmas ~110 cloud-hosted IPs (Google
  # Cloud, NL/DE/SG hosting) sent ~80% of allowed requests, each walking
  # 100-160 pages with current Chrome UAs and full browser headers, so
  # none of the header or UA tests above catch them. People don't browse
  # from data centres. AWS's managed HostingProviderIPList flags those
  # ranges; declared crawlers + link-preview bots (several run on cloud
  # hosts: Slack, ChatGPT-User, …) are scoped out. The group's
  # AnonymousIPList (VPNs, Tor, proxies) only counts — real visitors use
  # VPNs.
  #
  # ROLLOUT: HostingProviderIPList ran in count mode 29–30 Dec first.
  # 866 matching requests from 104 IPs in 24h: a dozen headless
  # scrapers (Google Cloud, Tencent, Alibaba) walking 25–131 pages each,
  # plus one-shot robots.txt / config probes. No Safari or iCloud
  # Private Relay traffic, no link-preview bots. Blocking since 30 Dec.
  # To go back to counting, re-add a count override for
  # HostingProviderIPList below.
  rule {
    name     = "BlockHostingProviders"
    priority = 9

    override_action {
      none {}
    }

    statement {
      managed_rule_group_statement {
        name        = "AWSManagedRulesAnonymousIpList"
        vendor_name = "AWS"

        rule_action_override {
          name = "AnonymousIPList"
          action_to_use {
            count {}
          }
        }

        scope_down_statement {
          not_statement {
            statement {
              regex_pattern_set_reference_statement {
                arn = aws_wafv2_regex_pattern_set.web_declared_crawlers.arn
                field_to_match {
                  single_header {
                    name = "user-agent"
                  }
                }
                text_transformation {
                  priority = 0
                  type     = "LOWERCASE"
                }
              }
            }
          }
        }
      }
    }

    visibility_config {
      cloudwatch_metrics_enabled = true
      metric_name                = "${var.name_prefix}-web-hosting-providers"
      sampled_requests_enabled   = true
    }
  }

  visibility_config {
    cloudwatch_metrics_enabled = true
    metric_name                = "${var.name_prefix}-web"
    sampled_requests_enabled   = true
  }
}

# ─── WAF logging ─────────────────────────────────────────────────────────────
# Captures the full per-request decision (terminating rule, matched
# fields, header values) — invaluable for diagnosing CRS false positives
# that `wafv2 get-sampled-requests` doesn't surface enough detail for.
# Flipped on out-of-band during the 2026-06-22 inquiry-upload debug
# session; adopted into TF here so a fresh apply keeps it. The
# `aws-waf-logs-` prefix on the log-group name is REQUIRED by WAF.
#
# Retention is 3 days — these logs are for incident triage, not audit.
# Bump if you start using them for analytics.
resource "aws_cloudwatch_log_group" "waf_web" {
  provider          = aws.us_east_1
  name              = "aws-waf-logs-${var.name_prefix}-web"
  retention_in_days = 3
}

resource "aws_wafv2_web_acl_logging_configuration" "web" {
  provider                = aws.us_east_1
  resource_arn            = aws_wafv2_web_acl.web.arn
  log_destination_configs = [aws_cloudwatch_log_group.waf_web.arn]
}

resource "aws_cloudfront_distribution" "web" {
  enabled         = true
  is_ipv6_enabled = true
  comment         = "${var.name_prefix} web"
  aliases         = [var.web_domain]
  price_class     = "PriceClass_100"
  web_acl_id      = aws_wafv2_web_acl.web.arn

  # S3 origin — static assets.
  origin {
    domain_name              = aws_s3_bucket.web_assets.bucket_regional_domain_name
    origin_id                = "s3-web-assets"
    origin_access_control_id = aws_cloudfront_origin_access_control.web_assets.id
  }

  # APIG origin — SSR. APIG forwards to Lambda; no signing collision.
  origin {
    domain_name = replace(aws_apigatewayv2_api.web.api_endpoint, "https://", "")
    origin_id   = "apigw-web"

    custom_origin_config {
      http_port              = 80
      https_port             = 443
      origin_protocol_policy = "https-only"
      origin_ssl_protocols   = ["TLSv1.2"]
    }
  }

  # Default behaviour: SSR (no cache).
  default_cache_behavior {
    target_origin_id       = "apigw-web"
    viewer_protocol_policy = "redirect-to-https"
    allowed_methods        = ["GET", "HEAD", "OPTIONS", "PUT", "POST", "PATCH", "DELETE"]
    cached_methods         = ["GET", "HEAD"]
    compress               = true

    # CachingDisabled + AllViewerExceptHostHeader (managed). APIG doesn't
    # sign, so no Authorization-collision workaround needed.
    cache_policy_id          = "4135ea2d-6df8-44a3-9df3-4b5a84be39ad"
    origin_request_policy_id = "b689b0a8-53d0-40ab-baf2-68738e2966ac"
  }

  # /_next/static/* — hashed filenames, safe to cache forever.
  ordered_cache_behavior {
    path_pattern           = "/_next/static/*"
    target_origin_id       = "s3-web-assets"
    viewer_protocol_policy = "redirect-to-https"
    allowed_methods        = ["GET", "HEAD"]
    cached_methods         = ["GET", "HEAD"]
    compress               = true
    cache_policy_id        = "658327ea-f89d-4fab-a63d-7e88639e58f6" # CachingOptimized
  }

  # /public/* — not hashed; honour the file's Cache-Control header.
  # (OpenNext sets reasonable defaults; CloudFront's CachingOptimized
  # respects origin Cache-Control via min/default/max TTLs.)
  ordered_cache_behavior {
    path_pattern           = "/public/*"
    target_origin_id       = "s3-web-assets"
    viewer_protocol_policy = "redirect-to-https"
    allowed_methods        = ["GET", "HEAD"]
    cached_methods         = ["GET", "HEAD"]
    compress               = true
    cache_policy_id        = "658327ea-f89d-4fab-a63d-7e88639e58f6"
  }

  # robots.txt + sitemap.xml are Next.js metadata *routes*
  # (web/src/app/robots.ts, sitemap.ts) rendered by the server Lambda —
  # OpenNext keeps them in its cache, not the assets bucket. They must
  # route to the Lambda, and must sit BEFORE the `*.txt` / `*.xml`
  # extension behaviours below (CloudFront takes the first match in
  # order). Without this, both 404'd in S3 (served as AccessDenied) and
  # robots.txt never reached a crawler (found 2026-11, months after the
  # July crawler incident it was meant to fix).
  dynamic "ordered_cache_behavior" {
    for_each = toset(["/robots.txt", "/sitemap.xml"])
    content {
      path_pattern             = ordered_cache_behavior.value
      target_origin_id         = "apigw-web"
      viewer_protocol_policy   = "redirect-to-https"
      allowed_methods          = ["GET", "HEAD"]
      cached_methods           = ["GET", "HEAD"]
      compress                 = true
      cache_policy_id          = "4135ea2d-6df8-44a3-9df3-4b5a84be39ad" # CachingDisabled (Next sets its own cache headers)
      origin_request_policy_id = "b689b0a8-53d0-40ab-baf2-68738e2966ac" # AllViewerExceptHostHeader
    }
  }

  # Root-level static assets. Next.js serves files from `web/public/`
  # at the URL root (e.g. `public/favicon.ico` → `/favicon.ico`), and
  # OpenNext copies them to the root of the assets bucket. Without
  # these path patterns, every static file at the root falls through
  # to the Lambda — and Next.js's metadata routes (icon/og/etc.) end
  # up serving empty bytes in OpenNext's runtime.
  #
  # One behaviour per extension because CloudFront patterns don't
  # support brace-expansion. Add more (`*.webp`, `*.txt`, …) as we
  # need them.
  dynamic "ordered_cache_behavior" {
    for_each = toset(["*.ico", "*.svg", "*.png", "*.jpg", "*.webp", "*.txt", "*.xml", "*.json", "*.webmanifest"])
    content {
      path_pattern           = ordered_cache_behavior.value
      target_origin_id       = "s3-web-assets"
      viewer_protocol_policy = "redirect-to-https"
      allowed_methods        = ["GET", "HEAD"]
      cached_methods         = ["GET", "HEAD"]
      compress               = true
      cache_policy_id        = "658327ea-f89d-4fab-a63d-7e88639e58f6" # CachingOptimized
    }
  }

  viewer_certificate {
    acm_certificate_arn      = var.acm_cert_arn
    ssl_support_method       = "sni-only"
    minimum_protocol_version = "TLSv1.2_2021"
  }

  restrictions {
    geo_restriction {
      restriction_type = "none"
    }
  }
}

# S3 bucket policy — let only THIS CloudFront distribution read.
data "aws_iam_policy_document" "web_assets_cloudfront_read" {
  statement {
    actions   = ["s3:GetObject"]
    resources = ["${aws_s3_bucket.web_assets.arn}/*"]
    principals {
      type        = "Service"
      identifiers = ["cloudfront.amazonaws.com"]
    }
    condition {
      test     = "StringEquals"
      variable = "AWS:SourceArn"
      values   = [aws_cloudfront_distribution.web.arn]
    }
  }
}

resource "aws_s3_bucket_policy" "web_assets" {
  bucket = aws_s3_bucket.web_assets.id
  policy = data.aws_iam_policy_document.web_assets_cloudfront_read.json
}

# ─── DNS — apex → CloudFront ────────────────────────────────────────────────
# Cloudflare's CNAME flattening makes this safe at the apex — the
# zone APIs return A/AAAA records to resolvers even though we wrote
# a CNAME. Without CNAME flattening this wouldn't be RFC-legal; with
# it, it Just Works.
#
# `proxied = false` because we don't want Cloudflare's CDN in front
# of CloudFront — that would double-cache, double-bill, and break
# the SSR path which depends on CloudFront's cache-disabled default.

resource "cloudflare_record" "web_apex" {
  zone_id = var.cloudflare_zone_id
  name    = "@" # apex
  type    = "CNAME"
  content = aws_cloudfront_distribution.web.domain_name
  ttl     = 1 # Auto
  proxied = false
  comment = "apex → web CloudFront distribution (modules/web/)"
}

# ─── Outputs ─────────────────────────────────────────────────────────────────

output "cloudfront_distribution_id" {
  description = "CloudFront distribution ID — for cache invalidations on deploy."
  value       = aws_cloudfront_distribution.web.id
}

output "server_lambda_name" {
  description = "Server Lambda function name — CI publishes new code to this name."
  value       = aws_lambda_function.web_server.function_name
}

output "assets_bucket_name" {
  description = "S3 bucket holding OpenNext static output. CI syncs `.open-next/assets/` here."
  value       = aws_s3_bucket.web_assets.id
}

output "apigateway_endpoint" {
  description = "APIG HTTP API endpoint (AWS-owned hostname). Useful for direct-poking the SSR fn before DNS lands."
  value       = aws_apigatewayv2_api.web.api_endpoint
}
