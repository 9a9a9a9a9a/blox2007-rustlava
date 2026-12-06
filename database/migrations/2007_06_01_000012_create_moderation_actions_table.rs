use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("moderation_actions", |table| {
            table.id();
            table.foreign_id("user_id").references("users").cascade_on_delete();
            table.foreign_id("moderator_id").references("users").cascade_on_delete();
            table.string("action_type").length(32);
            table.string("reason").length(120);
            table.string("source").length(64).default("Website");
            table.text("moderator_note").default("");
            table.timestamp("expires_at").nullable();
            table.boolean("is_active").default(true);
            table.timestamp("reactivated_at").nullable();
            table.timestamps();

            table.index(["user_id", "is_active"]);
        })
        .await?;

    tx.schema()
        .alter("assets", |table| {
            table.string("moderation_status").length(20).default("approved");
        })
        .await
}
