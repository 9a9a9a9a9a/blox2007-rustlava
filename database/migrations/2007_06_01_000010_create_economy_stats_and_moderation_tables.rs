use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table.big_integer("profile_views").default(0);
            table.big_integer("friends_invited").default(0);
            table.big_integer("invited_by_user_id").nullable();
        })
        .await?;

    tx.schema()
        .alter("assets", |table| {
            table.big_integer("views").default(0);
        })
        .await?;

    tx.schema()
        .create("robux_transactions", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("kind").length(32);
            table.big_integer("amount");
            table.big_integer("related_asset_id").nullable();
            table.big_integer("related_user_id").nullable();
            table.timestamps();

            table.index(["user_id", "kind", "created_at"]);
            table.index(["user_id", "created_at"]);
        })
        .await?;

    tx.schema()
        .create("stat_events", |table| {
            table.id();
            table.string("event_type").length(32);
            table.big_integer("user_id").index();
            table.big_integer("asset_id").nullable().index();
            table.timestamps();

            table.index(["event_type", "user_id", "created_at"]);
            table.index(["event_type", "asset_id", "created_at"]);
        })
        .await?;

    tx.schema()
        .create("abuse_reports", |table| {
            table.id();
            table.big_integer("reporter_id").nullable().index();
            table.string("target_type").length(32);
            table.big_integer("target_id").nullable();
            table.big_integer("target_user_id").nullable();
            table.string("category").length(64);
            table.text("comment").default("");
            table.string("return_url").default("");
            table.string("status").length(16).default("open");
            table.big_integer("resolved_by").nullable();
            table.timestamps();

            table.index(["status", "created_at"]);
        })
        .await?;

    tx.schema()
        .create("password_reset_tokens", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("token_hash").length(64).unique();
            table.timestamp("expires_at");
            table.timestamp("used_at").nullable();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("share_invites", |table| {
            table.id();
            table.foreign_id("sender_id").references("users").cascade_on_delete();
            table.string("sender_name").length(100);
            table.text("recipients");
            table.text("message").default("");
            table.timestamps();
        })
        .await
}
