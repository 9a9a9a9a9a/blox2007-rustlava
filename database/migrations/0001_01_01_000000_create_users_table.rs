use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("users", |table| {
            table.id();
            table.string("username").length(32).unique();
            table.string("email").nullable().unique();
            table.string("password");
            table.remember_token();
            table.text("blurb").default("");
            table.big_integer("robux").default(0);
            table.big_integer("tickets").default(0);
            table.boolean("is_admin").default(false);
            table
                .text("body_colors_json")
                .default(r#"{"head":24,"torso":23,"left_arm":24,"right_arm":24,"left_leg":119,"right_leg":119}"#);
            table.timestamp("last_seen_at").nullable();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("sessions", |table| {
            table.string("id").primary();
            table.big_integer("user_id").nullable().index();
            table.string("ip_address").length(45).nullable();
            table.text("user_agent").nullable();
            table.long_text("payload");
            table.timestamp("last_activity").index();
        })
        .await
}
