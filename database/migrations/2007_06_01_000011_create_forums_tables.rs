use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("forum_groups", |table| {
            table.id();
            table.string("name").length(100);
            table.integer("sort_order").default(0);
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("forums", |table| {
            table.id();
            table
                .foreign_id("forum_group_id")
                .references("forum_groups")
                .cascade_on_delete();
            table.string("name").length(120);
            table.text("description").default("");
            table.integer("sort_order").default(0);
            table.boolean("is_active").default(true);
            table.timestamps();

            table.index(["forum_group_id", "sort_order"]);
        })
        .await?;

    tx.schema()
        .create("forum_posts", |table| {
            table.id();
            table.foreign_id("forum_id").references("forums").cascade_on_delete();
            table.big_integer("thread_id").default(0).index();
            table.big_integer("parent_post_id").nullable().index();
            table.foreign_id("user_id").references("users").cascade_on_delete();
            table.string("subject").length(255);
            table.text("body");
            table.big_integer("views").default(0);
            table.boolean("is_pinned").default(false);
            table.boolean("is_locked").default(false);
            table.boolean("is_deleted").default(false);
            table.timestamp("last_reply_at").use_current();
            table.timestamps();

            table.index(["forum_id", "is_deleted", "is_pinned", "last_reply_at"]);
            table.index(["thread_id", "is_deleted", "created_at"]);
            table.index(["user_id", "is_deleted", "created_at"]);
        })
        .await
}
