// Haystack Tags Service v2
// Pure SQL against the 3-table schema: haystack_tags, haystack_tag_relations, haystack_point_tags

use sea_orm::{ConnectionTrait, DbErr, Statement};
use serde::{Deserialize, Serialize};

// ── Types ──

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagDefinition {
    pub tag_name: String,
    pub doc: Option<String>,
    pub category: String,
    pub deprecated: bool,
    pub source: Option<String>,
    pub usage_count: i64,
    pub parents: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagTreeNode {
    pub tag_name: String,
    pub doc: Option<String>,
    pub category: String,
    pub deprecated: bool,
    pub children: Vec<TagTreeNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PointTagEntry {
    pub serial_number: i32,
    pub point_type: String,
    /// Point index as stored in the tag tables (0-based).
    pub point_index: String,
    /// Same point as `t3000_point_read` / `t3000_point_write` expect (1-based).
    /// Without it an AI reading a tag gets index 0 for IN1 and writes one point off.
    pub point_index_1based: i32,
    pub point_id: String,
    pub tag_name: String,
}

/// Tag rows store 0-based indexes; every MCP point tool counts from 1.
fn one_based_index(stored: &str) -> i32 {
    stored.trim().parse::<i32>().map(|i| i + 1).unwrap_or(0)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateTagRequest {
    pub tag_name: String,
    pub doc: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateTagRequest {
    pub doc: Option<String>,
    pub deprecated: Option<bool>,
}

/// A point that references a tag — returned by get_points_for_tag.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagPointRef {
    pub serial_number: i32,
    pub point_type: String,
    pub point_index: String,
    pub point_id: String,
    pub label: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchPointTagUpdate {
    pub serial_number: i32,
    pub point_type: String,
    pub point_index: String,
    pub point_id: String,
    pub add_tags: Option<Vec<String>>,
    pub remove_tags: Option<Vec<String>>,
    pub set_tags: Option<Vec<String>>,
    pub brick_class: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceTagRequest {
    pub old_tag: String,
    pub new_tag: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPointsRequest {
    pub device_serials: Option<Vec<i32>>,
    pub point_types: Option<Vec<String>>,
    pub tag_filter: Option<Vec<String>>,
    pub label_filter: Option<String>,
    pub units_filter: Option<String>,
}

// ── Tag Definition CRUD ──

pub async fn list_tags(
    db: &impl ConnectionTrait,
    filter: Option<&str>,
) -> Result<Vec<TagDefinition>, DbErr> {
    let mut sql = String::from(
        "SELECT t.tag_name, t.doc, t.category, t.deprecated, t.source,
                (SELECT COUNT(*) FROM haystack_point_tags WHERE tag_name = t.tag_name) as usage_count
         FROM haystack_tags t WHERE 1=1",
    );
    // `filter` used to be an exact category match, so asking for "temp" returned
    // nothing even though a `temp` tag exists. It is now a case-insensitive
    // substring match over the tag name and its category.
    let mut filter_value: Option<String> = None;
    if let Some(raw) = filter {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            sql.push_str(
                " AND (LOWER(t.tag_name) LIKE ? OR LOWER(t.category) LIKE ?)",
            );
            let pattern = format!("%{}%", trimmed.to_lowercase());
            filter_value = Some(pattern);
        }
    }
    sql.push_str(" ORDER BY t.category, t.tag_name");

    let rows = match filter_value {
        Some(pattern) => {
            db.query_all(Statement::from_sql_and_values(
                sea_orm::DatabaseBackend::Sqlite,
                &sql,
                vec![pattern.clone().into(), pattern.into()],
            ))
            .await?
        }
        None => {
            db.query_all(Statement::from_string(
                sea_orm::DatabaseBackend::Sqlite,
                &sql,
            ))
            .await?
        }
    };

    let mut tags: Vec<TagDefinition> = Vec::new();
    for row in &rows {
        let tag_name: String = row.try_get("", "tag_name")?;
        let parents = get_parents(db, &tag_name).await?;
        tags.push(TagDefinition {
            tag_name,
            doc: row.try_get("", "doc").ok(),
            category: row.try_get("", "category").unwrap_or_default(),
            deprecated: row.try_get::<i32>("", "deprecated").unwrap_or(0) != 0,
            source: row.try_get("", "source").ok(),
            usage_count: row.try_get("", "usage_count").unwrap_or(0),
            parents,
        });
    }
    Ok(tags)
}

async fn get_parents(db: &impl ConnectionTrait, tag_name: &str) -> Result<Vec<String>, DbErr> {
    let rows = db
        .query_all(Statement::from_sql_and_values(
            sea_orm::DatabaseBackend::Sqlite,
            "SELECT parent_tag FROM haystack_tag_relations WHERE tag_name = ?",
            vec![tag_name.into()],
        ))
        .await?;
    Ok(rows
        .iter()
        .filter_map(|r| r.try_get::<String>("", "parent_tag").ok())
        .collect())
}

pub async fn create_tag(db: &impl ConnectionTrait, req: &CreateTagRequest) -> Result<(), String> {
    db.execute(Statement::from_sql_and_values(
        sea_orm::DatabaseBackend::Sqlite,
        "INSERT OR IGNORE INTO haystack_tags (tag_name, doc, category, deprecated, source) VALUES (?, ?, 'custom', 0, 'user')",
        vec![req.tag_name.clone().into(), req.doc.clone().into()],
    ))
    .await
    .map_err(|e| format!("Failed to create tag: {}", e))?;
    Ok(())
}

pub async fn update_tag(db: &impl ConnectionTrait, tag_name: &str, req: &UpdateTagRequest) -> Result<(), String> {
    if let Some(doc) = &req.doc {
        db.execute(Statement::from_sql_and_values(
            sea_orm::DatabaseBackend::Sqlite,
            "UPDATE haystack_tags SET doc = ? WHERE tag_name = ?",
            vec![doc.clone().into(), tag_name.into()],
        ))
        .await
        .map_err(|e| format!("Failed to update tag: {}", e))?;
    }
    if let Some(dep) = req.deprecated {
        db.execute(Statement::from_sql_and_values(
            sea_orm::DatabaseBackend::Sqlite,
            "UPDATE haystack_tags SET deprecated = ? WHERE tag_name = ?",
            vec![(dep as i32).into(), tag_name.into()],
        ))
        .await
        .map_err(|e| format!("Failed to update tag: {}", e))?;
    }
    Ok(())
}

pub async fn delete_tag(db: &impl ConnectionTrait, tag_name: &str) -> Result<(), String> {
    // Only delete if unused AND is custom (not standard)
    let row = db
        .query_one(Statement::from_sql_and_values(
            sea_orm::DatabaseBackend::Sqlite,
            "SELECT category, (SELECT COUNT(*) FROM haystack_point_tags WHERE tag_name = ?) as cnt FROM haystack_tags WHERE tag_name = ?",
            vec![tag_name.into(), tag_name.into()],
        ))
        .await
        .map_err(|e| format!("Query failed: {}", e))?;

    if let Some(r) = row {
        let cat: String = r.try_get("", "category").unwrap_or_default();
        let cnt: i64 = r.try_get("", "cnt").unwrap_or(0);
        if cat != "custom" {
            return Err("Cannot delete standard tags".into());
        }
        if cnt > 0 {
            return Err(format!("Tag '{}' is in use by {} point(s)", tag_name, cnt));
        }
    }

    db.execute(Statement::from_sql_and_values(
        sea_orm::DatabaseBackend::Sqlite,
        "DELETE FROM haystack_tags WHERE tag_name = ?",
        vec![tag_name.into()],
    ))
    .await
    .map_err(|e| format!("Failed to delete tag: {}", e))?;
    Ok(())
}

pub async fn replace_tag(db: &impl ConnectionTrait, req: &ReplaceTagRequest) -> Result<(), String> {
    db.execute(Statement::from_sql_and_values(
        sea_orm::DatabaseBackend::Sqlite,
        "UPDATE haystack_point_tags SET tag_name = ? WHERE tag_name = ?",
        vec![req.new_tag.clone().into(), req.old_tag.clone().into()],
    ))
    .await
    .map_err(|e| format!("Failed to replace tag: {}", e))?;
    Ok(())
}

/// Return all points that use a given tag, with their labels.
pub async fn get_points_for_tag(
    db: &impl ConnectionTrait,
    tag_name: &str,
) -> Result<Vec<TagPointRef>, String> {
    let rows = db
        .query_all(Statement::from_sql_and_values(
            sea_orm::DatabaseBackend::Sqlite,
            r#"SELECT pt.serial_number, pt.point_type, pt.point_index, pt.point_id,
                      COALESCE(i.label, o.label, v.label, pt.point_id) as label
               FROM haystack_point_tags pt
               LEFT JOIN t3_input_points i
                 ON pt.serial_number = i.serial_number
                AND pt.point_type = 'INPUT'
                AND CAST(pt.point_index AS INTEGER) = i.point_index
               LEFT JOIN t3_output_points o
                 ON pt.serial_number = o.serial_number
                AND pt.point_type = 'OUTPUT'
                AND CAST(pt.point_index AS INTEGER) = o.point_index
               LEFT JOIN t3_variable_points v
                 ON pt.serial_number = v.serial_number
                AND pt.point_type = 'VARIABLE'
                AND CAST(pt.point_index AS INTEGER) = v.point_index
               WHERE pt.tag_name = ?
               ORDER BY pt.serial_number, pt.point_type, pt.point_index
               LIMIT 200"#,
            vec![tag_name.into()],
        ))
        .await
        .map_err(|e| format!("Query failed: {}", e))?;

    let mut points = Vec::new();
    for row in rows {
        let sn: i32 = row.try_get("", "serial_number").unwrap_or(0);
        let pt: String = row.try_get("", "point_type").unwrap_or_default();
        let pi: String = row.try_get("", "point_index").unwrap_or_default();
        let pid: String = row.try_get("", "point_id").unwrap_or_default();
        let label: String = row.try_get("", "label").unwrap_or_default();
        points.push(TagPointRef {
            serial_number: sn,
            point_type: pt,
            point_index: pi,
            point_id: pid,
            label,
        });
    }
    Ok(points)
}

/// Force-delete a custom tag, removing all point associations first.
pub async fn force_delete_tag(
    db: &impl ConnectionTrait,
    tag_name: &str,
) -> Result<(), String> {
    // Only custom tags can be force-deleted
    let row = db
        .query_one(Statement::from_sql_and_values(
            sea_orm::DatabaseBackend::Sqlite,
            "SELECT category FROM haystack_tags WHERE tag_name = ?",
            vec![tag_name.into()],
        ))
        .await
        .map_err(|e| format!("Query failed: {}", e))?;

    if let Some(r) = row {
        let cat: String = r.try_get("", "category").unwrap_or_default();
        if cat != "custom" {
            return Err("Cannot delete standard tags".into());
        }
    } else {
        return Err("Tag not found".into());
    }

    // Delete point associations first
    db.execute(Statement::from_sql_and_values(
        sea_orm::DatabaseBackend::Sqlite,
        "DELETE FROM haystack_point_tags WHERE tag_name = ?",
        vec![tag_name.into()],
    ))
    .await
    .map_err(|e| format!("Failed to remove tag from points: {}", e))?;

    // Then delete the tag itself
    db.execute(Statement::from_sql_and_values(
        sea_orm::DatabaseBackend::Sqlite,
        "DELETE FROM haystack_tags WHERE tag_name = ?",
        vec![tag_name.into()],
    ))
    .await
    .map_err(|e| format!("Failed to delete tag: {}", e))?;

    Ok(())
}

// ── Tag Tree ──

pub async fn get_tag_tree(db: &impl ConnectionTrait) -> Result<Vec<TagTreeNode>, DbErr> {
    let tags = list_tags(db, None).await?;
    let relations = db
        .query_all(Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            "SELECT tag_name, parent_tag FROM haystack_tag_relations",
        ))
        .await?;

    let mut children_map: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    let mut has_parent: std::collections::HashSet<String> = std::collections::HashSet::new();

    for row in &relations {
        let child: String = row.try_get("", "tag_name").unwrap_or_default();
        let parent: String = row.try_get("", "parent_tag").unwrap_or_default();
        children_map.entry(parent.clone()).or_default().push(child.clone());
        has_parent.insert(child);
    }

    let tag_map: std::collections::HashMap<String, &TagDefinition> = tags
        .iter()
        .map(|t| (t.tag_name.clone(), t))
        .collect();

    fn build_node(
        name: &str,
        tag_map: &std::collections::HashMap<String, &TagDefinition>,
        children_map: &std::collections::HashMap<String, Vec<String>>,
    ) -> TagTreeNode {
        let tag = tag_map.get(name);
        let children = children_map
            .get(name)
            .map(|kids| {
                kids.iter()
                    .map(|k| build_node(k, tag_map, children_map))
                    .collect()
            })
            .unwrap_or_default();
        TagTreeNode {
            tag_name: name.to_string(),
            doc: tag.and_then(|t| t.doc.clone()),
            category: tag.map(|t| t.category.clone()).unwrap_or_default(),
            deprecated: tag.map(|t| t.deprecated).unwrap_or(false),
            children,
        }
    }

    // Roots = tags without parents
    let roots: Vec<TagTreeNode> = tags
        .iter()
        .filter(|t| !has_parent.contains(&t.tag_name))
        .map(|t| build_node(&t.tag_name, &tag_map, &children_map))
        .collect();

    Ok(roots)
}

// ── Point Tag Operations ──

fn placeholders(count: usize) -> String {
    vec!["?"; count].join(",")
}

pub async fn get_point_tags(
    db: &impl ConnectionTrait,
    serial_numbers: &[i32],
    point_type: Option<&str>,
) -> Result<Vec<PointTagEntry>, DbErr> {
    if serial_numbers.is_empty() {
        return Ok(Vec::new());
    }
    let mut values: Vec<sea_orm::Value> = serial_numbers.iter().map(|&s| s.into()).collect();
    let mut sql = format!(
        "SELECT serial_number, point_type, point_index, point_id, tag_name
         FROM haystack_point_tags WHERE serial_number IN ({})",
        placeholders(serial_numbers.len())
    );
    if let Some(pt) = point_type {
        sql.push_str(" AND point_type = ?");
        values.push(pt.into());
    }
    sql.push_str(" ORDER BY serial_number, point_type, point_index, tag_name");

    let rows = db
        .query_all(Statement::from_sql_and_values(
            sea_orm::DatabaseBackend::Sqlite,
            &sql,
            values,
        ))
        .await?;

    Ok(rows
        .iter()
        .filter_map(|r| {
            let stored_index: String = r.try_get("", "point_index").ok()?;
            Some(PointTagEntry {
                serial_number: r.try_get("", "serial_number").ok()?,
                point_type: r.try_get("", "point_type").ok()?,
                point_index: stored_index.clone(),
                point_index_1based: one_based_index(&stored_index),
                point_id: r.try_get("", "point_id").ok()?,
                tag_name: r.try_get("", "tag_name").ok()?,
            })
        })
        .collect())
}

pub async fn batch_update_point_tags(
    db: &impl ConnectionTrait,
    updates: &[BatchPointTagUpdate],
) -> Result<(), String> {
    for update in updates {
        // Ensure point_id is correct
        let point_id = &update.point_id;

        // Apply set_tags (replaces all)
        if let Some(tags) = &update.set_tags {
            // Delete existing
            db.execute(Statement::from_sql_and_values(
                sea_orm::DatabaseBackend::Sqlite,
                "DELETE FROM haystack_point_tags WHERE serial_number = ? AND point_type = ? AND point_index = ?",
                vec![
                    update.serial_number.into(),
                    update.point_type.clone().into(),
                    update.point_index.clone().into(),
                ],
            ))
            .await
            .map_err(|e| format!("Delete failed: {}", e))?;
            // Insert new
            for tag in tags {
                db.execute(Statement::from_sql_and_values(
                    sea_orm::DatabaseBackend::Sqlite,
                    "INSERT OR IGNORE INTO haystack_point_tags (serial_number, point_type, point_index, point_id, tag_name) VALUES (?, ?, ?, ?, ?)",
                    vec![
                        update.serial_number.into(),
                        update.point_type.clone().into(),
                        update.point_index.clone().into(),
                        point_id.clone().into(),
                        tag.clone().into(),
                    ],
                ))
                .await
                .map_err(|e| format!("Insert failed: {}", e))?;
            }
        } else {
            // Apply add_tags
            if let Some(add) = &update.add_tags {
                for tag in add {
                    db.execute(Statement::from_sql_and_values(
                        sea_orm::DatabaseBackend::Sqlite,
                        "INSERT OR IGNORE INTO haystack_point_tags (serial_number, point_type, point_index, point_id, tag_name) VALUES (?, ?, ?, ?, ?)",
                        vec![
                            update.serial_number.into(),
                            update.point_type.clone().into(),
                            update.point_index.clone().into(),
                            point_id.clone().into(),
                            tag.clone().into(),
                        ],
                    ))
                    .await
                    .map_err(|e| format!("Insert failed: {}", e))?;
                }
            }
            // Apply remove_tags
            if let Some(remove) = &update.remove_tags {
                for tag in remove {
                    db.execute(Statement::from_sql_and_values(
                        sea_orm::DatabaseBackend::Sqlite,
                        "DELETE FROM haystack_point_tags WHERE serial_number = ? AND point_type = ? AND point_index = ? AND tag_name = ?",
                        vec![
                            update.serial_number.into(),
                            update.point_type.clone().into(),
                            update.point_index.clone().into(),
                            tag.clone().into(),
                        ],
                    ))
                    .await
                    .map_err(|e| format!("Delete failed: {}", e))?;
                }
            }
        }

        // Apply brick_class — manual assignment (auto_assigned=0)
        if let Some(ref bc) = update.brick_class {
            let bc_trimmed = bc.trim();
            if bc_trimmed.is_empty() || bc_trimmed.eq_ignore_ascii_case("none") {
                // Remove manual brick class assignment
                db.execute(Statement::from_sql_and_values(
                    sea_orm::DatabaseBackend::Sqlite,
                    "DELETE FROM HAYSTACK_POINT_BRICK_CLASS WHERE serial_number = ? AND point_type = ? AND point_index = ? AND auto_assigned = 0",
                    vec![
                        update.serial_number.into(),
                        update.point_type.clone().into(),
                        update.point_index.clone().into(),
                    ],
                ))
                .await
                .map_err(|e| format!("Brick class delete failed: {}", e))?;
            } else {
                db.execute(Statement::from_sql_and_values(
                    sea_orm::DatabaseBackend::Sqlite,
                    "INSERT OR REPLACE INTO HAYSTACK_POINT_BRICK_CLASS (serial_number, point_type, point_index, brick_class, auto_assigned) VALUES (?, ?, ?, ?, 0)",
                    vec![
                        update.serial_number.into(),
                        update.point_type.clone().into(),
                        update.point_index.clone().into(),
                        bc_trimmed.to_string().into(),
                    ],
                ))
                .await
                .map_err(|e| format!("Brick class insert failed: {}", e))?;
            }
        }
    }
    Ok(())
}

// ── Search ──

pub async fn search_points(
    db: &impl ConnectionTrait,
    req: &SearchPointsRequest,
) -> Result<Vec<PointTagEntry>, DbErr> {
    let mut sql = "SELECT DISTINCT pt.serial_number, pt.point_type, pt.point_index, pt.point_id, pt.tag_name
         FROM haystack_point_tags pt WHERE 1=1".to_string();
    let mut values: Vec<sea_orm::Value> = Vec::new();

    if let Some(serials) = &req.device_serials {
        if !serials.is_empty() {
            sql.push_str(&format!(" AND pt.serial_number IN ({})", placeholders(serials.len())));
            values.extend(serials.iter().map(|&s| sea_orm::Value::from(s)));
        }
    }
    if let Some(types) = &req.point_types {
        if !types.is_empty() {
            sql.push_str(&format!(" AND pt.point_type IN ({})", placeholders(types.len())));
            values.extend(types.iter().map(|t| sea_orm::Value::from(t.clone())));
        }
    }
    if let Some(tags) = &req.tag_filter {
        if !tags.is_empty() {
            sql.push_str(&format!(" AND pt.tag_name IN ({})", placeholders(tags.len())));
            values.extend(tags.iter().map(|t| sea_orm::Value::from(t.clone())));
        }
    }
    sql.push_str(" ORDER BY pt.serial_number, pt.point_type, pt.point_index");

    let rows = db
        .query_all(Statement::from_sql_and_values(
            sea_orm::DatabaseBackend::Sqlite,
            &sql,
            values,
        ))
        .await?;

    Ok(rows
        .iter()
        .filter_map(|r| {
            let stored_index: String = r.try_get("", "point_index").ok()?;
            Some(PointTagEntry {
                serial_number: r.try_get("", "serial_number").ok()?,
                point_type: r.try_get("", "point_type").ok()?,
                point_index: stored_index.clone(),
                point_index_1based: one_based_index(&stored_index),
                point_id: r.try_get("", "point_id").ok()?,
                tag_name: r.try_get("", "tag_name").ok()?,
            })
        })
        .collect())
}
// Auto-tagging from point data (called during FFI sync)
//
/// Derive basic Haystack tags from point properties.
/// Compatible replacement for the old haystack_service::upsert_from_point_data.
pub async fn auto_tag_point(
    db: &impl ConnectionTrait,
    point_table: &str,
    serial_number: i32,
    point_index: u32,
    label: Option<&str>,
    digital_analog: Option<i32>,
    units: Option<&str>,
) -> Result<(), String> {
    let point_type = match point_table {
        "INPUTS" => "INPUT",
        "OUTPUTS" => "OUTPUT",
        "VARIABLES" => "VARIABLE",
        _ => return Ok(()),
    };
    let point_id = format!(
        "dev{}.{}{}",
        serial_number,
        match point_type { "INPUT" => "in", "OUTPUT" => "out", _ => "var" },
        point_index
    );
    let point_index_str = point_index.to_string();
    // Don't re-tag points that already have tags
    let existing = db.query_one(Statement::from_sql_and_values(
        sea_orm::DatabaseBackend::Sqlite,
        "SELECT COUNT(*) as cnt FROM haystack_point_tags WHERE serial_number = ? AND point_type = ? AND point_index = ?",
        vec![serial_number.into(), point_type.into(), point_index_str.clone().into()],
    )).await.map_err(|e| format!("Query failed: {}", e))?;
    if let Some(r) = existing {
        if r.try_get::<i64>("", "cnt").unwrap_or(0) > 0 { return Ok(()); }
    }
    let is_digital = digital_analog.map(|da| da == 1).unwrap_or(false);
    let mut tags: Vec<String> = vec!["point".to_string()];
    match point_type {
        "INPUT" => { tags.push("sensor".to_string()); }
        "OUTPUT" => {
            if is_digital { tags.push("cmd".to_string()); }
            else { tags.push("actuator".to_string()); }
        }
        _ => {}
    }
    if let Some(u) = units {
        let u = u.to_lowercase();
        if u.contains("deg.c") || u.contains("celsius") { tags.push("temp".to_string()); tags.push("degC".to_string()); }
        else if u.contains("deg.f") || u.contains("fahrenheit") { tags.push("temp".to_string()); tags.push("degF".to_string()); }
        else if u.contains("%rh") || u.contains("humidity") { tags.push("humidity".to_string()); }
        else if u.contains("ppm") { tags.push("co2".to_string()); }
        else if u.contains("pa") || u.contains("pascal") { tags.push("pressure".to_string()); }
        else if u.contains("cfm") { tags.push("air".to_string()); tags.push("flow".to_string()); }
        else if u.contains("kw") { tags.push("power".to_string()); }
        else if u.contains("volt") { tags.push("voltage".to_string()); }
        else if u.contains("amp") || u.contains("ma") { tags.push("current".to_string()); }
        else if u.contains("%") { tags.push("percent".to_string()); }
        else if u.contains("fpm") { tags.push("air".to_string()); tags.push("velocity".to_string()); }
    }
    if let Some(lbl) = label {
        let lower = lbl.to_lowercase();
        if lower.contains("temp") && !tags.contains(&"temp".to_string()) { tags.push("temp".to_string()); }
        if lower.contains("setpoint") || lower.contains("sp ") { tags.push("setpoint".to_string()); }
        if lower.contains("alarm") || lower.contains("fault") { tags.push("alarm".to_string()); }
        if lower.contains("status") || lower.contains("run ") { tags.push("status".to_string()); tags.push("run".to_string()); }
        if lower.contains("enable") { tags.push("enable".to_string()); }
        if lower.contains("damper") { tags.push("damper".to_string()); }
        if lower.contains("valve") { tags.push("valve".to_string()); }
        if lower.contains("fan") { tags.push("fan".to_string()); }
        if lower.contains("pump") { tags.push("pump".to_string()); }
        if lower.contains("supply") || lower.contains("discharge") { tags.push("discharge".to_string()); }
        if lower.contains("return") || lower.contains("exhaust") { tags.push("return".to_string()); }
        if lower.contains("outside") || lower.contains("oat") { tags.push("outside".to_string()); }
    }
    for tag in &tags {
        let _ = db.execute(Statement::from_sql_and_values(
            sea_orm::DatabaseBackend::Sqlite,
            "INSERT OR IGNORE INTO haystack_point_tags (serial_number, point_type, point_index, point_id, tag_name) VALUES (?, ?, ?, ?, ?)",
            vec![serial_number.into(), point_type.into(), point_index_str.clone().into(), point_id.clone().into(), tag.clone().into()],
        )).await;
    }
    Ok(())
}

/// Force re-derive tags for all points on the given devices.
/// Clears existing point tags first, then reads device points and auto-tags them.
pub async fn rebuild_tags_for_serials(
    db: &impl ConnectionTrait,
    serial_numbers: &[i32],
) -> Result<usize, String> {
    if serial_numbers.is_empty() {
        return Ok(0);
    }

    let sn_list = serial_numbers
        .iter()
        .map(|s| s.to_string())
        .collect::<Vec<_>>()
        .join(",");

    // 1. Delete existing point tags for these serials
    db.execute(Statement::from_string(
        sea_orm::DatabaseBackend::Sqlite,
        format!(
            "DELETE FROM haystack_point_tags WHERE serial_number IN ({})",
            sn_list
        ),
    ))
    .await
    .map_err(|e| format!("Failed to clear tags: {}", e))?;

    // 2. Read inputs, outputs, variables for these serials
    let mut tagged = 0usize;

    // Inputs
    let input_rows = db
        .query_all(Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            format!(
                "SELECT SerialNumber, Input_Index, Full_Label, Label, Digital_Analog, Units \
                 FROM INPUTS WHERE SerialNumber IN ({})",
                sn_list
            ),
        ))
        .await
        .map_err(|e| format!("Failed to read inputs: {}", e))?;

    for row in &input_rows {
        let sn: i32 = row.try_get("", "SerialNumber").unwrap_or(0);
        let idx_str: Option<String> = row.try_get("", "Input_Index").ok();
        let idx: i32 = idx_str.as_deref().and_then(|s| s.parse().ok()).unwrap_or(0);
        let full_label: Option<String> = row.try_get("", "Full_Label").ok();
        let label: Option<String> = row.try_get("", "Label").ok();
        let da: Option<i32> = row.try_get("", "Digital_Analog").ok();
        let units: Option<String> = row.try_get("", "Units").ok();
        let lbl = full_label.as_deref().or(label.as_deref());
        auto_tag_point(db, "INPUTS", sn, idx as u32, lbl, da, units.as_deref()).await?;
        tagged += 1;
    }

    // Outputs
    let output_rows = db
        .query_all(Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            format!(
                "SELECT SerialNumber, Output_Index, Full_Label, Label, Digital_Analog, Units \
                 FROM OUTPUTS WHERE SerialNumber IN ({})",
                sn_list
            ),
        ))
        .await
        .map_err(|e| format!("Failed to read outputs: {}", e))?;

    for row in &output_rows {
        let sn: i32 = row.try_get("", "SerialNumber").unwrap_or(0);
        let idx_str: Option<String> = row.try_get("", "Output_Index").ok();
        let idx: i32 = idx_str.as_deref().and_then(|s| s.parse().ok()).unwrap_or(0);
        let full_label: Option<String> = row.try_get("", "Full_Label").ok();
        let label: Option<String> = row.try_get("", "Label").ok();
        let da: Option<i32> = row.try_get("", "Digital_Analog").ok();
        let units: Option<String> = row.try_get("", "Units").ok();
        let lbl = full_label.as_deref().or(label.as_deref());
        auto_tag_point(db, "OUTPUTS", sn, idx as u32, lbl, da, units.as_deref()).await?;
        tagged += 1;
    }

    // Variables
    let var_rows = db
        .query_all(Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            format!(
                "SELECT SerialNumber, Variable_Index, Full_Label, Label, Digital_Analog, Units \
                 FROM VARIABLES WHERE SerialNumber IN ({})",
                sn_list
            ),
        ))
        .await
        .map_err(|e| format!("Failed to read variables: {}", e))?;

    for row in &var_rows {
        let sn: i32 = row.try_get("", "SerialNumber").unwrap_or(0);
        let idx_str: Option<String> = row.try_get("", "Variable_Index").ok();
        let idx: i32 = idx_str.as_deref().and_then(|s| s.parse().ok()).unwrap_or(0);
        let full_label: Option<String> = row.try_get("", "Full_Label").ok();
        let label: Option<String> = row.try_get("", "Label").ok();
        let da: Option<i32> = row.try_get("", "Digital_Analog").ok();
        let units: Option<String> = row.try_get("", "Units").ok();
        let lbl = full_label.as_deref().or(label.as_deref());
        auto_tag_point(db, "VARIABLES", sn, idx as u32, lbl, da, units.as_deref()).await?;
        tagged += 1;
    }

    Ok(tagged)
}

/// Parse official Project Haystack defs.json and re-seed standard tags.
pub async fn reseed_standard_tags(db: &impl ConnectionTrait, defs_json: &serde_json::Value) -> Result<usize, String> {
    // Clear existing standard tags and relations
    db.execute(Statement::from_string(
        sea_orm::DatabaseBackend::Sqlite,
        "DELETE FROM haystack_tag_relations WHERE tag_name IN (SELECT tag_name FROM haystack_tags WHERE category = 'haystack')",
    ))
    .await
    .map_err(|e| format!("Failed to clear relations: {}", e))?;

    db.execute(Statement::from_string(
        sea_orm::DatabaseBackend::Sqlite,
        "DELETE FROM haystack_tags WHERE category = 'haystack'",
    ))
    .await
    .map_err(|e| format!("Failed to clear standard tags: {}", e))?;

    let rows = defs_json["rows"].as_array()
        .ok_or("Invalid defs.json: missing rows array")?;

    let mut count = 0usize;
    let mut relations: Vec<(String, String)> = Vec::new();

    for row in rows {
        let def_val = row["def"]["val"].as_str()
            .or_else(|| row["def"].as_str())
            .unwrap_or("");
        if def_val.is_empty() { continue; }

        let doc = row["doc"].as_str().unwrap_or("");

        // Insert tag
        let escaped_name = def_val.replace('\'', "''");
        let escaped_doc = doc.replace('\'', "''");
        db.execute(Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            format!("INSERT OR IGNORE INTO haystack_tags (tag_name, doc, category, deprecated, source) VALUES ('{}', '{}', 'haystack', 0, 'v4')", escaped_name, escaped_doc),
        ))
        .await
        .map_err(|e| format!("Failed to insert '{}': {}", def_val, e))?;
        count += 1;

        // Collect parent relations from "is" array
        if let Some(parents) = row["is"].as_array() {
            for parent in parents {
                let p = parent["val"].as_str()
                    .or_else(|| parent.as_str())
                    .unwrap_or("");
                if !p.is_empty() {
                    relations.push((def_val.to_string(), p.to_string()));
                }
            }
        }
    }

    // Insert relations
    for (child, parent) in &relations {
        let c = child.replace('\'', "''");
        let p = parent.replace('\'', "''");
        db.execute(Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            format!("INSERT OR IGNORE INTO haystack_tag_relations (tag_name, parent_tag) VALUES ('{}', '{}')", c, p),
        ))
        .await
        .map_err(|e| format!("Failed to insert relation {}→{}: {}", child, parent, e))?;
    }

    Ok(count)
}
