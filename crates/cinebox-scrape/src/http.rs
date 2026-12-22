//! 刮削用的 HTTP 客户端：每个刮削器一个实例，带代理、超时、请求间隔（限速）与失败重试。

use std::time::{Duration, Instant};

use parking_lot::Mutex;
use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};

use crate::{Error, Result};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ProxyMode {
    /// 直连
    None,
    /// 使用系统代理设置（Windows 的 Internet 选项 / 环境变量）
    #[default]
    System,
    /// 指定代理：http://、https://、socks5:// 开头
    Custom,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct ProxyConfig {
    pub mode: ProxyMode,
    pub url: String,
    pub username: String,
    /// 密码不写入配置，由上层从系统凭据管理器取出后传入
    #[serde(skip)]
    pub password: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct HttpConfig {
    pub proxy: ProxyConfig,
    pub timeout_secs: u64,
    /// 两次请求之间的最短间隔（毫秒），避免请求过快被限流
    pub interval_ms: u64,
    pub user_agent: String,
}

impl Default for HttpConfig {
    fn default() -> Self {
        Self {
            proxy: ProxyConfig::default(),
            timeout_secs: 20,
            interval_ms: 800,
            user_agent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"
                .into(),
        }
    }
}

pub struct Http {
    client: Client,
    interval: Duration,
    last: Mutex<Option<Instant>>,
}

impl Http {
    pub fn new(cfg: &HttpConfig) -> Result<Self> {
        let mut b = Client::builder()
            .timeout(Duration::from_secs(cfg.timeout_secs.clamp(3, 120)))
            .connect_timeout(Duration::from_secs(cfg.timeout_secs.clamp(3, 30)))
            .user_agent(cfg.user_agent.clone())
            .gzip(true);
        match cfg.proxy.mode {
            ProxyMode::None => b = b.no_proxy(),
            ProxyMode::System => {}
            ProxyMode::Custom => {
                let url = cfg.proxy.url.trim();
                if url.is_empty() {
                    return Err(Error::Config("已选择自定义代理，但没有填写代理地址".into()));
                }
                let mut p = reqwest::Proxy::all(url).map_err(|e| Error::Config(format!("代理地址无效：{e}")))?;
                if !cfg.proxy.username.is_empty() {
                    p = p.basic_auth(&cfg.proxy.username, cfg.proxy.password.as_deref().unwrap_or(""));
                }
                b = b.proxy(p);
            }
        }
        let client = b.build().map_err(|e| Error::Config(e.to_string()))?;
        Ok(Self { client, interval: Duration::from_millis(cfg.interval_ms.min(10_000)), last: Mutex::new(None) })
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    /// 按请求间隔等待
    fn throttle(&self) {
        let mut last = self.last.lock();
        if let Some(t) = *last {
            let since = t.elapsed();
            if since < self.interval {
                std::thread::sleep(self.interval - since);
            }
        }
        *last = Some(Instant::now());
    }

    /// 发送请求：限速；网络错误、429、5xx 最多重试 2 次（指数退避）
    pub fn send(&self, make: impl Fn(&Client) -> RequestBuilder, throttle: bool) -> Result<Response> {
        let mut last_err = None;
        for attempt in 0..3 {
            if throttle {
                self.throttle();
            }
            match make(&self.client).send() {
                Ok(r) if r.status() == StatusCode::TOO_MANY_REQUESTS || r.status().is_server_error() => {
                    last_err = Some(Error::Http(format!("服务器返回 {}", r.status())));
                }
                Ok(r) if r.status() == StatusCode::FORBIDDEN => {
                    return Err(Error::Http("被拒绝访问（403），可能需要更换网络或代理".into()));
                }
                Ok(r) if !r.status().is_success() => return Err(Error::Http(format!("服务器返回 {}", r.status()))),
                Ok(r) => return Ok(r),
                Err(e) => {
                    last_err = Some(Error::Http(if e.is_timeout() {
                        "请求超时，请检查网络或代理设置".into()
                    } else if e.is_connect() {
                        "无法连接服务器，请检查网络或代理设置".into()
                    } else {
                        e.to_string()
                    }))
                }
            }
            std::thread::sleep(Duration::from_millis(800 * 2u64.pow(attempt)));
        }
        Err(last_err.unwrap_or_else(|| Error::Http("请求失败".into())))
    }

    /// 下载图片（CDN，不限速）
    pub fn bytes(&self, url: &str) -> Result<Vec<u8>> {
        let r = self.send(|c| c.get(url), false)?;
        let b = r.bytes().map_err(|e| Error::Http(e.to_string()))?;
        Ok(b.to_vec())
    }
}
