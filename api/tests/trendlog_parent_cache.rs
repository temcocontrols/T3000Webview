//! Parent-id cache: key equality and initial size.

use t3_webview_api::t3_device::trendlog_parent_cache::{ParentKey, TrendlogParentCache};


    #[test]
    fn test_parent_key_equality() {
        let key1 = ParentKey {
            serial_number: 237219,
            panel_id: 1,
            point_id: "IN1".to_string(),
            point_index: 1,
            point_type: "INPUT".to_string(),
        };

        let key2 = ParentKey {
            serial_number: 237219,
            panel_id: 1,
            point_id: "IN1".to_string(),
            point_index: 1,
            point_type: "INPUT".to_string(),
        };

        assert_eq!(key1, key2);
    }

    #[test]
    fn test_cache_creation() {
        let cache = TrendlogParentCache::new(500);
        assert_eq!(cache.size().unwrap(), 0);
    }
