use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("inbox_messages", |table| {
            table.id();
            table.foreign_id("sender_id").references("users").cascade_on_delete();
            table.foreign_id("recipient_id").references("users").cascade_on_delete();
            table.string("subject").length(200);
            table.text("body");
            table.boolean("is_read").default(false);
            table.boolean("is_archived").default(false);
            table.boolean("is_system").default(false);
            table.timestamps();

            table.index(["recipient_id", "is_archived", "created_at"]);
            table.index(["sender_id", "created_at"]);
        })
        .await
}
