//! Mirror of `packages/app-i18n/src/locales/zh/onboarding.ts` (locale data, 21 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/onboarding.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "continue": "继续",
  "back": "上一步",
  "skip": "跳过",
  "welcome": {
    "title": "欢迎使用 Kimi Code",
    "subtitle": "为专业开发者打造的 AI 编程工作台",
    "languageLabel": "语言",
    "themeLabel": "外观"
  },
  "login": {
    "title": "选择配置模型",
    "subtitle": "选择驱动 Kimi Code 的模型服务，之后可在「设置」中更改。",
    "kimiTitle": "登录 Kimi 账号",
    "kimiHint": "使用 Kimi 会员权益，开箱即用",
    "kimiCnTitle": "Kimi Code",
    "kimiCnHint": "使用 kimi.com 账号登录",
    "kimiOverseasTitle": "Kimi Code",
    "kimiOverseasHint": "使用 kimi.ai 账号登录",
    "customProviderTitle": "添加自定义供应商",
    "customProviderHint": "使用自己的 API Key，接入 OpenAI 兼容等模型服务",
    "loggedInTitle": "已登录 Kimi 账号",
    "loggedInHint": "模型服务已就绪，可以开始使用",
    "finish": "完成",
    "skip": "跳过，稍后再说"
  }
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("continue", "继续"),
        ("back", "上一步"),
        ("skip", "跳过"),
        ("welcome.title", "欢迎使用 Kimi Code"),
        ("welcome.subtitle", "为专业开发者打造的 AI 编程工作台"),
        ("welcome.languageLabel", "语言"),
        ("welcome.themeLabel", "外观"),
        ("login.title", "选择配置模型"),
        ("login.subtitle", "选择驱动 Kimi Code 的模型服务，之后可在「设置」中更改。"),
        ("login.kimiTitle", "登录 Kimi 账号"),
        ("login.kimiHint", "使用 Kimi 会员权益，开箱即用"),
        ("login.kimiCnTitle", "Kimi Code"),
        ("login.kimiCnHint", "使用 kimi.com 账号登录"),
        ("login.kimiOverseasTitle", "Kimi Code"),
        ("login.kimiOverseasHint", "使用 kimi.ai 账号登录"),
        ("login.customProviderTitle", "添加自定义供应商"),
        ("login.customProviderHint", "使用自己的 API Key，接入 OpenAI 兼容等模型服务"),
        ("login.loggedInTitle", "已登录 Kimi 账号"),
        ("login.loggedInHint", "模型服务已就绪，可以开始使用"),
        ("login.finish", "完成"),
        ("login.skip", "跳过，稍后再说"),
    ]
}
