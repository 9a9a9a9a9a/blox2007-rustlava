use laravel::http::middleware::PreventRequestForgery;
use laravel::prelude::*;

use crate::http::handlers::{
    abuse_report, admin, assets, auth, badges, browse, catalog, css, error, forum, friends, game,
    games, home, ide, info, install, items, membership, my, places, thumbs, users,
};

pub fn routes(route: &mut Router) {
    route.get("/", home::show);
    route.get("/default.aspx", home::show);

    route.get("/login", auth::show_login);
    route.get("/login/default.aspx", auth::show_login);
    route.post("/login/default.aspx", auth::login);
    route.post("/login/logout.aspx", auth::logout);
    route.get("/login/new.aspx", auth::show_register);
    route.post("/login/new.aspx", auth::register);
    route.get("/login/resetpasswordrequest.aspx", auth::show_reset_password_request);
    route.post("/login/resetpasswordrequest.aspx", auth::submit_reset_password_request);
    route.get("/login/resetpassword.aspx", auth::show_reset_password);
    route.post("/login/resetpassword.aspx", auth::submit_reset_password);

    route.get("/browse.aspx", browse::index);
    route.get("/games.aspx", games::index);
    route.get("/catalog.aspx", catalog::index);
    route.get("/item.aspx", items::show);
    route.post("/item.aspx", items::action);
    route.get("/model.aspx", items::show);
    route.post("/model.aspx", items::action);
    route.get("/user.aspx", users::show);
    route.get("/friends.aspx", friends::index);
    route.get("/place.aspx", places::show);
    route.get("/badges.aspx", badges::index);

    route.get("/about.aspx", info::about);
    route.get("/info/about.aspx", info::about);
    route.get("/info/termsofservice.aspx", info::terms);
    route.get("/info/privacy.aspx", info::privacy);
    route.get("/info/eula.htm", info::eula);
    route.get("/info/eula.aspx", info::eula);
    route.get("/info/jobs.aspx", info::jobs);
    route.get("/info/contactus.aspx", info::contact);
    route.get("/info/blog.aspx", info::blog);
    route.get("/blog.aspx", info::blog);
    route.get("/parents.aspx", info::parents);
    route.get("/help.aspx", info::help);
    route.get("/help/builderman.aspx", info::help);

    route.get("/abusereport/userprofile.aspx", abuse_report::show_user_profile);
    route.post("/abusereport/userprofile.aspx", abuse_report::submit_user_profile);
    route.get("/abusereport/message.aspx", abuse_report::show_message);
    route.post("/abusereport/message.aspx", abuse_report::submit_message);
    route.get("/abusereport/asset.aspx", abuse_report::show_asset);
    route.post("/abusereport/asset.aspx", abuse_report::submit_asset);
    route.get("/abusereport/forumpost.aspx", abuse_report::show_forum_post);
    route.post("/abusereport/forumpost.aspx", abuse_report::submit_forum_post);
    route.get("/abusereport/ingamechat.aspx", abuse_report::show_in_game_chat);

    route.get("/forum", forum::index);
    route.get("/forum/default.aspx", forum::index);
    route.get("/forum/showforumgroup.aspx", forum::show_group);
    route.get("/forum/showforum.aspx", forum::show_forum);
    route.get("/forum/showpost.aspx", forum::show_post);
    route.get("/forum/addpost.aspx", forum::show_add_post);
    route.post("/forum/addpost.aspx", forum::submit_add_post);
    route.get("/forum/editpost.aspx", forum::show_edit_post);
    route.post("/forum/editpost.aspx", forum::submit_edit_post);
    route.get("/forum/moderate", forum::moderate_home);
    route.get("/forum/moderate/default.aspx", forum::moderate_home);
    route.get("/forum/moderate/moderateforum.aspx", forum::moderate_forum);
    route.get("/forum/moderate/editpost.aspx", forum::show_edit_post);
    route.post("/forum/moderate/editpost.aspx", forum::submit_edit_post);
    route.get("/forum/moderate/deletepost.aspx", forum::show_delete_post);
    route.post("/forum/moderate/deletepost.aspx", forum::delete_post);
    route.get("/forum/moderate/thread-move.aspx", forum::show_move_thread);
    route.post("/forum/moderate/thread-move.aspx", forum::submit_move_thread);
    route.get("/forum/moderate/movepost.aspx", forum::show_move_thread);
    route.post("/forum/moderate/movepost.aspx", forum::submit_move_thread);
    route.post("/forum/moderate/threadaction.aspx", forum::thread_action);
    route.post("/forum/moderate/reportaction.aspx", forum::moderate_report_action);
    route.get("/forum/search", forum::search);
    route.get("/forum/search/default.aspx", forum::search);
    route.get("/forum/msgs", forum::msgs);
    route.get("/forum/msgs/default.aspx", forum::msgs);
    route.get("/forum/user/showallusers.aspx", forum::show_all_users);
    route.get("/forum/user/userprofile.aspx", forum::user_profile);
    route.get("/forum/user/myforums.aspx", forum::my_forums);
    route.get("/forum/user/createuser.aspx", forum::create_user_redirect);

    route.get("/my/profile.aspx", my::profile::show_profile);
    route.post("/my/profile.aspx", my::profile::update_profile);
    route.get("/my/accountbalance.aspx", my::profile::show_account_balance);
    route.get("/my/character.aspx", my::character::show);
    route.post("/my/character.aspx", my::character::update_character);
    route.post("/my/uploadshirt.aspx", my::character::upload_shirt);
    route.get("/my/editfriends.aspx", my::friends::show_edit_friends);
    route.post("/my/editfriends.aspx", my::friends::delete_friend);
    route.get("/my/friendinvitation.aspx", my::friends::show_invitation);
    route.post("/my/friendinvitation.aspx", my::friends::handle_invitation);
    route.get("/my/inviteafriend.aspx", my::invite::show);
    route.post("/my/inviteafriend.aspx", my::invite::send);
    route.get("/my/inbox.aspx", my::messages::show_inbox);
    route.post("/my/inbox.aspx", my::messages::delete_from_inbox);
    route.get("/my/privatemessage.aspx", my::messages::show_private_message);
    route.post("/my/privatemessage.aspx", my::messages::handle_private_message);
    route.get("/my/place.aspx", my::place::show_place);
    route.post("/my/place.aspx", my::place::update_place);
    route.get("/my/item.aspx", my::place::show_item);
    route.post("/my/item.aspx", my::place::update_item);

    route.get("/admin", admin::show);
    route.get("/admin/default.aspx", admin::show);
    route.post("/admin/default.aspx", admin::action);
    route.get("/admin/moderation", admin::show_moderation);
    route.get("/admin/moderation/default.aspx", admin::show_moderation);
    route.post("/admin/moderation/default.aspx", admin::image_moderation_action);
    route.get("/membership/notapproved.aspx", membership::show_not_approved);
    route.post("/membership/notapproved.aspx", membership::reactivate_account);
    route.get(
        "/membership/legacyclosedaccount.aspx",
        membership::show_legacy_closed_account,
    );
    route.get("/error/default.aspx", error::default);
    route.get("/error/doesntexist.aspx", error::doesnt_exist);
    route.get("/error/unsafeinput.aspx", error::unsafe_input);
    route.get("/maintenance", admin::show_maintenance);
    route.get("/maintenance.aspx", admin::show_maintenance);

    route.get("/css/roblox.css", css::show);
    route.get("/css/allcss.ashx", css::show);
    route.get("/favicon.ico", css::favicon);

    route.get("/thumbs/avatar.ashx", thumbs::avatar);
    route.get("/thumbs/asset.ashx", thumbs::asset);
    route.get("/asset", assets::show);
    route.get("/data/get.ashx", assets::show);
    route
        .post("/data/upload.ashx", ide::upload_data)
        .without_middleware::<PreventRequestForgery>();

    route.get("/asset/bodycolors.ashx", game::body_colors);
    route.get("/asset/shirtgraphic.ashx", game::shirt_graphic);
    route.get("/game/gameserver.ashx", game::gameserver_script);
    route.get("/game/visit.ashx", game::visit);
    route.get("/game/edit.ashx", game::edit);
    route.get("/game/studio.ashx", game::edit);
    route.get("/game/join.ashx", game::join);
    route.get("/game/statistics.ashx", game::statistics);
    route.get("/game/placelauncher.ashx", game::place_launcher);
    route.get("/game/help.aspx", game::help);
    route.get("/game/keepalivepinger.ashx", game::keep_alive);
    route.get("/game/clientpresence.ashx", game::client_presence);
    route
        .post("/game/machineconfiguration.ashx", game::machine_configuration)
        .without_middleware::<PreventRequestForgery>();
    route.get("/login/negotiate.ashx", game::negotiate);
    route
        .post("/abusereport/ingamechathandler.ashx", game::abuse_report)
        .without_middleware::<PreventRequestForgery>();
    route
        .post("/error/lua.ashx", game::lua_error)
        .without_middleware::<PreventRequestForgery>();
    route.get("/error/reportdialog.aspx", game::error_report_dialog);
    route
        .post("/error/dmp.ashx", game::error_dmp)
        .without_middleware::<PreventRequestForgery>();

    route.get("/start.aspx", ide::play_start);
    route.get("/ide/start.aspx", ide::start);
    route.get("/ide/upload.aspx", ide::show_upload);
    route.get("/game/upload.aspx", ide::show_upload);
    route.get("/ui/save.aspx", ide::show_save_model);
    route.get("/ide/clienttoolbox.aspx", ide::client_toolbox);

    route.get("/uri/uri.xml", install::manifest_xml);
    route.get("/uri.xml", install::manifest_xml);

    route.get("/install", install::show_default);
    route.get("/install/default.aspx", install::show_default);
    route.get("/install/launchgame.aspx", install::show_launch_game);
    route.get("/install/blox2007launcher.exe", install::download_launcher_win);
    route.get("/install/blox2007setup.exe", install::download_launcher_win);
    route.get("/install/blox2007-launcher", install::download_launcher_linux);
    route.get("/install/blox2007client-windows.zip", install::download_package_win);
    route.get("/install/blox2007client-linux.tar.gz", install::download_package_linux);
    route.get("/install/package.zip", install::download_package_win);

    route
        .fallback(error::not_found)
        .without_middleware::<PreventRequestForgery>();
}
