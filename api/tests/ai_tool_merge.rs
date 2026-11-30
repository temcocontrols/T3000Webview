//! Tool-definition merging for external MCP tools.

use t3_webview_api::ai::providers::ToolDef;
use t3_webview_api::ai::routes::merge_tool_defs;


    fn tool(name: &str) -> ToolDef {
        ToolDef {
            name: name.to_string(),
            description: String::new(),
            input_schema: serde_json::json!({}),
        }
    }

    #[test]
    fn external_tools_are_appended_and_builtins_win_on_clash() {
        let merged = merge_tool_defs(
            vec![tool("t3000_point_read"), tool("t3000_point_write")],
            vec![tool("mock_echo"), tool("t3000_point_write"), tool("")],
        );

        let names: Vec<&str> = merged.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["t3000_point_read", "t3000_point_write", "mock_echo"]);
    }
