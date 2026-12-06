use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("friendships", |table| {
            table.id();
            table.foreign_id("requester_id").references("users").cascade_on_delete();
            table.foreign_id("recipient_id").references("users").cascade_on_delete();
            table.string("status").length(16).default("pending");
            table.timestamps();

            table.unique(["requester_id", "recipient_id"]);
            table.index(["recipient_id", "status"]);
        })
        .await
}
