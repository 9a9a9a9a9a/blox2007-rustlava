use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("assets", |table| {
            table.id();
            table.foreign_id("creator_id").references("users").cascade_on_delete();
            table.string("asset_type").length(24);
            table.string("name").length(100);
            table.text("description").default("");
            table.boolean("is_public").default(true);
            table.boolean("is_featured").default(false);
            table.boolean("is_for_sale").default(false);
            table.big_integer("price_robux").nullable();
            table.big_integer("price_tickets").nullable();
            table.integer("max_players").default(8);
            table.big_integer("visits").default(0);
            table.big_integer("favorites").default(0);
            table.boolean("allow_copying").default(false);
            table.boolean("allow_comments").default(true);
            table.string("storage_path").nullable();
            table.string("thumbnail_path").nullable();
            table.timestamps();

            table.index(["asset_type", "is_public"]);
            table.index(["asset_type", "is_featured"]);
            table.index(["creator_id", "asset_type"]);
        })
        .await?;

    tx.schema()
        .create("user_assets", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("asset_id").constrained().cascade_on_delete();
            table.boolean("is_equipped").default(false);
            table.timestamps();

            table.index(["user_id", "asset_id"]);
            table.index(["user_id", "is_equipped"]);
        })
        .await
}
