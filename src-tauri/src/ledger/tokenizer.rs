use serde::Serialize;
use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Serialize, Debug, Clone)]
pub struct ScreenToken {
    pub id: u32,
    pub text: String,
    pub type_name: String,
    pub bounds: [i32; 4],
}

#[derive(Serialize, Debug, Clone)]
pub struct TokenizeResult {
    pub window_title: String,
    pub app_exe: String,
    pub tokens: Vec<ScreenToken>,
}

static NEXT_ID: AtomicU32 = AtomicU32::new(1);
const MAX_TOKENS_PER_CAPTURE: usize = 250;

fn get_next_id() -> u32 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

fn get_exe_for_pid(pid: u32) -> String {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return String::new();
        }

        let mut buf = [0u16; 260];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(handle);

        if ok != 0 {
            let path = String::from_utf16_lossy(&buf[..size as usize]);
            path.rsplit('\\').next().unwrap_or(&path).to_string()
        } else {
            String::new()
        }
    }
}

fn is_password_field(_element: &uiautomation::UIElement) -> bool {
    false
}

fn get_control_type_name(control_type: uiautomation::types::ControlType) -> &'static str {
    use uiautomation::types::ControlType;
    match control_type {
        ControlType::Button => "Button",
        ControlType::Calendar => "Calendar",
        ControlType::CheckBox => "CheckBox",
        ControlType::ComboBox => "ComboBox",
        ControlType::Edit => "Edit",
        ControlType::Hyperlink => "Hyperlink",
        ControlType::Image => "Image",
        ControlType::List => "List",
        ControlType::ListItem => "ListItem",
        ControlType::Menu => "Menu",
        ControlType::MenuBar => "MenuBar",
        ControlType::MenuItem => "MenuItem",
        ControlType::Pane => "Pane",
        ControlType::ProgressBar => "ProgressBar",
        ControlType::RadioButton => "RadioButton",
        ControlType::ScrollBar => "ScrollBar",
        ControlType::SemanticZoom => "SemanticZoom",
        ControlType::Separator => "Separator",
        ControlType::Slider => "Slider",
        ControlType::Spinner => "Spinner",
        ControlType::SplitButton => "SplitButton",
        ControlType::Tab => "Tab",
        ControlType::TabItem => "TabItem",
        ControlType::Table => "Table",
        ControlType::Text => "Text",
        ControlType::TitleBar => "TitleBar",
        ControlType::ToolBar => "ToolBar",
        ControlType::ToolTip => "ToolTip",
        ControlType::Tree => "Tree",
        ControlType::TreeItem => "TreeItem",
        ControlType::Custom => "Custom",
        ControlType::Document => "Document",
        ControlType::Group => "Group",
        ControlType::Header => "Header",
        ControlType::HeaderItem => "HeaderItem",
        ControlType::DataGrid => "DataGrid",
        ControlType::AppBar => "AppBar",
        _ => "Unknown",
    }
}

fn is_interactive_control_type(control_type: uiautomation::types::ControlType) -> bool {
    use uiautomation::types::ControlType;
    matches!(
        control_type,
        ControlType::Button
            | ControlType::Edit
            | ControlType::ListItem
            | ControlType::MenuItem
            | ControlType::TabItem
            | ControlType::Hyperlink
            | ControlType::Text
            | ControlType::Document
            | ControlType::Custom
            | ControlType::CheckBox
            | ControlType::ComboBox
            | ControlType::RadioButton
            | ControlType::TreeItem
    )
}

fn walk_tree_recursive(
    element: &uiautomation::UIElement,
    walker: &uiautomation::UITreeWalker,
    tokens: &mut Vec<ScreenToken>,
    depth: u32,
    max_depth: u32,
) {
    if depth > max_depth || tokens.len() >= MAX_TOKENS_PER_CAPTURE {
        return;
    }

    let result: anyhow::Result<()> = (|| {
        if element.is_offscreen()? {
            return Ok(());
        }

        let rect = element.get_bounding_rectangle()?;
        if rect.get_width() <= 0 || rect.get_height() <= 0 {
            return Ok(());
        }

        if is_password_field(element) {
            return Ok(());
        }

        let mut text = element.get_name()?;
        let control_type = element.get_control_type()?;

        if text.is_empty() && control_type == uiautomation::types::ControlType::Edit {
            use uiautomation::patterns::UIValuePattern;
            if let Ok(vp) = element.get_pattern::<UIValuePattern>() {
                if let Ok(value) = vp.get_value() {
                    text = value;
                }
            }
        }

        if text.is_empty() && !is_interactive_control_type(control_type) {
            return Ok(());
        }

        let type_name = get_control_type_name(control_type).to_string();

        if !text.trim().is_empty() {
            tokens.push(ScreenToken {
                id: get_next_id(),
                text,
                type_name,
                bounds: [
                    rect.get_left(),
                    rect.get_top(),
                    rect.get_width(),
                    rect.get_height(),
                ],
            });
        }

        Ok(())
    })();

    if let Err(e) = result {
        log::warn!("Skipped element: {}", e);
    }

    let mut child = walker.get_first_child(element).ok();
    while let Some(child_element) = child {
        if tokens.len() >= MAX_TOKENS_PER_CAPTURE {
            break;
        }
        walk_tree_recursive(&child_element, walker, tokens, depth + 1, max_depth);
        child = walker.get_next_sibling(&child_element).ok();
    }
}

fn find_foreground_window(
    automation: &uiautomation::UIAutomation,
) -> anyhow::Result<uiautomation::UIElement> {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_null() {
        return Err(anyhow::anyhow!("No foreground window found"));
    }

    let element = automation.element_from_handle((hwnd as isize).into())?;
    Ok(element)
}

fn tokenize_internal(max_depth: u32) -> anyhow::Result<TokenizeResult> {
    let automation = uiautomation::UIAutomation::new()?;
    let foreground = find_foreground_window(&automation)?;
    let window_title = foreground.get_name().unwrap_or_default();
    let pid = foreground.get_process_id()?;

    let app_exe = get_exe_for_pid(pid);

    let lower_title = window_title.to_lowercase();
    let lower_exe = app_exe.to_lowercase();

    // Ignore Windows Desktop / Taskbar entirely
    if lower_exe.contains("explorer.exe")
        && (lower_title.contains("desktop")
            || lower_title.contains("program manager")
            || lower_title.contains("taskbar")
            || lower_title.is_empty())
    {
        return Ok(TokenizeResult {
            window_title,
            app_exe,
            tokens: Vec::new(),
        });
    }

    let private_exes = [
        "1password",
        "bitwarden",
        "lastpass",
        "keepass",
        "pass",
        "vault",
        "bank",
        "lock",
        "auth",
        "crypto",
        "wallet",
        "ledgerhq",
    ];

    let private_titles = [
        "login",
        "sign in",
        "password",
        "private",
        "incognito",
        "inprivate",
        "authenticate",
        "2fa",
        "mfa",
        "token",
    ];

    // Privacy shielding for other apps
    let exe_lower = app_exe.to_lowercase();
    let title_lower = window_title.to_lowercase();

    let matches_exe = private_exes.iter().any(|&e| exe_lower.contains(e));
    let matches_title = private_titles.iter().any(|&t| title_lower.contains(t));

    if matches_exe || matches_title {
        log::debug!(
            "Ledger Privacy Shield activated: Dropped context from [{} - {}]",
            app_exe,
            window_title
        );
        return Ok(TokenizeResult {
            window_title,
            app_exe,
            tokens: Vec::new(),
        });
    }

    let walker = automation.get_control_view_walker()?;

    let mut tokens = Vec::new();
    walk_tree_recursive(&foreground, &walker, &mut tokens, 0, max_depth);

    Ok(TokenizeResult {
        window_title,
        app_exe,
        tokens,
    })
}

pub async fn tokenize_foreground() -> anyhow::Result<TokenizeResult> {
    let result = tokio::task::spawn_blocking(|| tokenize_internal(30)).await??;

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_screen_token_serialize() {
        let token = ScreenToken {
            id: 1,
            text: "Test Button".to_string(),
            type_name: "Button".to_string(),
            bounds: [10, 20, 100, 50],
        };

        let json = serde_json::to_string(&token).unwrap();
        assert!(json.contains("\"id\":1"));
        assert!(json.contains("\"text\":\"Test Button\""));
        assert!(json.contains("\"type_name\":\"Button\""));
        assert!(json.contains("\"bounds\":[10,20,100,50]"));
    }

    #[test]
    fn test_tokenize_result_serialize() {
        let result = TokenizeResult {
            window_title: "Test Window".to_string(),
            app_exe: "test.exe".to_string(),
            tokens: vec![ScreenToken {
                id: 1,
                text: "Button 1".to_string(),
                type_name: "Button".to_string(),
                bounds: [0, 0, 50, 50],
            }],
        };

        let json = serde_json::to_string(&result).unwrap();
        assert!(json.contains("\"window_title\":\"Test Window\""));
        assert!(json.contains("\"app_exe\":\"test.exe\""));
        assert!(json.contains("\"tokens\""));
    }
}
