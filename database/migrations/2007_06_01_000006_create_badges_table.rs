use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("badges", |table| {
            table.id();
            table.string("slug").length(64).unique();
            table.string("name").length(100);
            table.text("description").default("");
            table.string("category").length(32).default("community");
            table.string("image_path");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("user_badges", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("badge_id").constrained().cascade_on_delete();
            table.timestamp("awarded_at").use_current();
            table.timestamps();

            table.unique(["user_id", "badge_id"]);
        })
        .await
}
